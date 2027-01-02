//! Android: the calls of `dev.prism.gestures.Tilt` (`android/java/`).
use std::sync::OnceLock;

use bevy::log::error;
use jni::objects::{GlobalRef, JClass, JFloatArray, JObject, JValue};
use jni::{JNIEnv, JavaVM};

/// The class: a thread of Rust's own only finds Android's, so it is asked of the activity once.
static CLASS: OnceLock<GlobalRef> = OnceLock::new();

const ACTIVITY: &str = "Landroid/app/Activity;";

fn class(env: &mut JNIEnv, activity: &JObject) -> jni::errors::Result<GlobalRef> {
    if let Some(c) = CLASS.get() {
        return Ok(c.clone());
    }
    let loader = env.call_method(activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let name = env.new_string("dev.prism.gestures.Tilt")?;
    let found = env.call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[(&name).into()])?.l()?;
    let found = env.new_global_ref(found)?;
    Ok(CLASS.get_or_init(|| found).clone())
}

/// Runs `f` with the class and the activity; what goes wrong is logged and gives `T`'s default.
fn with<T: Default>(what: &str, f: impl FnOnce(&mut JNIEnv, &JClass, &JObject) -> jni::errors::Result<T>) -> T {
    let Some(app) = bevy::android::ANDROID_APP.get() else { return T::default() };
    // SAFETY: both pointers are the running app's, valid as long as it runs; the activity is only borrowed
    let (vm, activity) = unsafe { (JavaVM::from_raw(app.vm_as_ptr().cast()), JObject::from_raw(app.activity_as_ptr().cast())) };
    let done = vm.and_then(|vm| {
        let mut env = vm.attach_current_thread_permanently()?;
        let done = env.with_local_frame(16, |env| {
            let class = class(env, &activity)?;
            f(env, class.as_obj().into(), &activity)
        });
        if done.is_err() && env.exception_check()? {
            env.exception_describe()?;
            env.exception_clear()?;
        }
        done
    });
    done.unwrap_or_else(|e| {
        error!("prism.gestures: {what}: {e}");
        T::default()
    })
}

pub fn listen(on: bool) -> bool {
    with("listen", |env, c, a| env.call_static_method(c, "listen", format!("({ACTIVITY}Z)Z"), &[a.into(), JValue::Bool(on.into())])?.z())
}

/// Right, up and towards the player, in m/s²: what the sensor feels, which is up when the phone lies still.
pub fn down() -> Option<[f32; 3]> {
    with("down", |env, c, _| {
        let a: JFloatArray = env.call_static_method(c, "down", "()[F", &[])?.l()?.into();
        let mut v = [0.0; 3];
        if env.get_array_length(&a)? < 3 {
            return Ok(None);
        }
        env.get_float_array_region(&a, 0, &mut v)?;
        Ok(Some(v))
    })
}
