//! Android: the calls of `dev.prism.phone.Phone` (`android/java/`).
use std::path::PathBuf;
use std::sync::OnceLock;

use bevy::log::error;
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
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
    let name = env.new_string("dev.prism.phone.Phone")?;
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
        error!("prism.phone: {what}: {e}");
        T::default()
    })
}

/// A method that takes the activity only and gives nothing.
fn call(what: &str) {
    with(what, |env, c, a| env.call_static_method(c, what, format!("({ACTIVITY})V"), &[a.into()])?.v());
}

fn text(what: &str) -> String {
    with(what, |env, c, a| {
        let s: JString = env.call_static_method(c, what, format!("({ACTIVITY}){STRING}"), &[a.into()])?.l()?.into();
        Ok(env.get_string(&s)?.into())
    })
}

pub fn tap(kind: i32) {
    with("tap", |env, c, a| env.call_static_method(c, "tap", format!("({ACTIVITY}I)V"), &[a.into(), JValue::Int(kind)])?.v());
}

pub fn vibrate(milliseconds: i32, strength: i32) {
    with("vibrate", |env, c, a| {
        env.call_static_method(c, "vibrate", format!("({ACTIVITY}II)V"), &[a.into(), JValue::Int(milliseconds), JValue::Int(strength)])?.v()
    });
}

pub fn notifications() -> i32 {
    with("notifications", |env, c, a| env.call_static_method(c, "notifications", format!("({ACTIVITY})I"), &[a.into()])?.i())
}

pub fn ask_notifications() {
    call("askNotifications");
}

pub fn notify_in(id: &str, title: &str, text: &str, seconds: i64) {
    with("notifyIn", |env, c, a| {
        let (id, title, text) = (env.new_string(id)?, env.new_string(title)?, env.new_string(text)?);
        let args = [a.into(), (&id).into(), (&title).into(), (&text).into(), JValue::Long(seconds)];
        env.call_static_method(c, "notifyIn", format!("({ACTIVITY}{STRING}{STRING}{STRING}J)V"), &args)?.v()
    });
}

pub fn cancel(id: &str) {
    with("cancel", |env, c, a| {
        let id = env.new_string(id)?;
        env.call_static_method(c, "cancel", format!("({ACTIVITY}{STRING})V"), &[a.into(), (&id).into()])?.v()
    });
}

pub fn cancel_all() {
    call("cancelAll");
}

pub fn opened_by() -> String {
    text("openedBy")
}

pub fn keep_awake(on: bool) {
    with("keepAwake", |env, c, a| env.call_static_method(c, "keepAwake", format!("({ACTIVITY}Z)V"), &[a.into(), JValue::Bool(on.into())])?.v());
}

pub fn open_link(url: &str) {
    with("openLink", |env, c, a| {
        let url = env.new_string(url)?;
        env.call_static_method(c, "openLink", format!("({ACTIVITY}{STRING})V"), &[a.into(), (&url).into()])?.v()
    });
}

pub fn picture_file() -> PathBuf {
    text("pictureFile").into()
}

pub fn share(words: &str, picture: bool) {
    with("share", |env, c, a| {
        let words = env.new_string(words)?;
        env.call_static_method(c, "share", format!("({ACTIVITY}{STRING}Z)V"), &[a.into(), (&words).into(), JValue::Bool(picture.into())])?.v()
    });
}

pub fn ask_review() {
    call("askReview");
}
