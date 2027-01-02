//! Android: the calls of `dev.prism.store.Store` (`android/java/`).
use std::sync::OnceLock;

use bevy::log::error;
use jni::objects::{GlobalRef, JClass, JObject, JString};
use jni::{JNIEnv, JavaVM};

/// The class: a thread of Rust's own only finds Android's, so it is asked of the activity once.
static CLASS: OnceLock<GlobalRef> = OnceLock::new();

const ACTIVITY: &str = "Landroid/app/Activity;";
const STRING: &str = "Ljava/lang/String;";

fn class(env: &mut JNIEnv, activity: &JObject) -> jni::errors::Result<GlobalRef> {
    if let Some(c) = CLASS.get() {
        return Ok(c.clone());
    }
    let loader = env.call_method(activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let name = env.new_string("dev.prism.store.Store")?;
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
        error!("prism.store: {what}: {e}");
        T::default()
    })
}

fn flag(what: &str) -> bool {
    with(what, |env, c, _| env.call_static_method(c, what, "()Z", &[])?.z())
}

/// A method that gives a text, asked about `id` when there is one.
fn text(what: &str, id: Option<&str>) -> String {
    with(what, |env, c, _| {
        let s: JString = match id {
            Some(id) => {
                let id = env.new_string(id)?;
                env.call_static_method(c, what, format!("({STRING}){STRING}"), &[(&id).into()])?.l()?.into()
            }
            None => env.call_static_method(c, what, format!("(){STRING}"), &[])?.l()?.into(),
        };
        Ok(env.get_string(&s)?.into())
    })
}

/// A method that needs the activity and an id.
fn ask(what: &str, id: &str) -> bool {
    with(what, |env, c, a| {
        let id = env.new_string(id)?;
        env.call_static_method(c, what, format!("({ACTIVITY}{STRING})Z"), &[a.into(), (&id).into()])?.z()
    })
}

pub fn start(goods: &str) {
    with("start", |env, c, a| {
        let goods = env.new_string(goods)?;
        env.call_static_method(c, "start", format!("({ACTIVITY}{STRING})V"), &[a.into(), (&goods).into()])?.v()
    });
}

pub fn state() -> i32 {
    with("state", |env, c, _| env.call_static_method(c, "state", "()I", &[])?.i())
}

pub fn restore() {
    with("restore", |env, c, _| env.call_static_method(c, "restore", "()V", &[])?.v());
}

pub fn price(id: &str) -> String {
    text("price", Some(id))
}

pub fn title(id: &str) -> String {
    text("title", Some(id))
}

pub fn result() -> String {
    text("takeResult", None)
}

pub fn paid() -> String {
    text("paid", None)
}

pub fn owns(id: &str) -> bool {
    ask("owns", id)
}

pub fn buy(id: &str) -> bool {
    ask("buy", id)
}

pub fn is_open() -> bool {
    flag("isOpen")
}

pub fn given(id: &str) -> bool {
    with("given", |env, c, _| {
        let id = env.new_string(id)?;
        env.call_static_method(c, "given", format!("({STRING})Z"), &[(&id).into()])?.z()
    })
}
