//! Android: the calls of `dev.prism.ads.Ads` (`android/java/`).
use std::sync::OnceLock;

use bevy::log::error;
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};

use crate::Kind;

/// The class: a thread of Rust's own only finds Android's, so it is asked of the activity once.
static CLASS: OnceLock<GlobalRef> = OnceLock::new();

const ACTIVITY: &str = "Landroid/app/Activity;";
const STRING: &str = "Ljava/lang/String;";

fn class(env: &mut JNIEnv, activity: &JObject) -> jni::errors::Result<GlobalRef> {
    if let Some(c) = CLASS.get() {
        return Ok(c.clone());
    }
    let loader = env.call_method(activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
    let name = env.new_string("dev.prism.ads.Ads")?;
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
        error!("prism.ads: {what}: {e}");
        T::default()
    })
}

fn flag(what: &str) -> bool {
    with(what, |env, c, _| env.call_static_method(c, what, "()Z", &[])?.z())
}

fn number(what: &str) -> i32 {
    with(what, |env, c, _| env.call_static_method(c, what, "()I", &[])?.i())
}

pub fn start(audience: &str, rating: &str, europe: bool) {
    with("start", |env, c, a| {
        let (who, rating) = (env.new_string(audience)?, env.new_string(rating)?);
        env.call_static_method(c, "start", format!("({ACTIVITY}{STRING}{STRING}Z)V"), &[a.into(), (&who).into(), (&rating).into(), JValue::Bool(europe.into())])?.v()
    });
}

pub fn state() -> i32 {
    number("state")
}

pub fn prepare(kind: Kind, unit: &str) {
    with("prepare", |env, c, a| {
        let unit = env.new_string(unit)?;
        env.call_static_method(c, "prepare", format!("({ACTIVITY}I{STRING})V"), &[a.into(), JValue::Int(kind as i32), (&unit).into()])?.v()
    });
}

pub fn is_ready(kind: Kind) -> bool {
    with("isReady", |env, c, a| env.call_static_method(c, "isReady", format!("({ACTIVITY}I)Z"), &[a.into(), JValue::Int(kind as i32)])?.z())
}

pub fn show(kind: Kind) -> bool {
    with("show", |env, c, a| env.call_static_method(c, "show", format!("({ACTIVITY}I)Z"), &[a.into(), JValue::Int(kind as i32)])?.z())
}

pub fn result(kind: Kind) -> String {
    with("takeResult", |env, c, _| {
        let s: JString = env.call_static_method(c, "takeResult", format!("(I){STRING}"), &[JValue::Int(kind as i32)])?.l()?.into();
        Ok(env.get_string(&s)?.into())
    })
}

pub fn is_showing() -> bool {
    flag("isShowing")
}

pub fn show_banner(unit: &str, top: bool) {
    with("showBanner", |env, c, a| {
        let unit = env.new_string(unit)?;
        env.call_static_method(c, "showBanner", format!("({ACTIVITY}{STRING}Z)V"), &[a.into(), (&unit).into(), JValue::Bool(top.into())])?.v()
    });
}

pub fn hide_banner() {
    with("hideBanner", |env, c, _| env.call_static_method(c, "hideBanner", "()V", &[])?.v());
}

/// In the pixels of the screen.
pub fn banner_height() -> i32 {
    number("bannerHeight")
}

pub fn has_privacy_choices() -> bool {
    flag("hasPrivacyChoices")
}

pub fn show_privacy_choices() {
    with("showPrivacyChoices", |env, c, a| env.call_static_method(c, "showPrivacyChoices", format!("({ACTIVITY})V"), &[a.into()])?.v());
}
