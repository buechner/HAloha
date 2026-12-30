//! Makes the app the home screen, which Android starts with the device and again after an error.
//! Other apps may not open a window by themselves.

use jni::errors::Error;
use jni::objects::{JObject, JValue};
use jni::{Env, JavaVM, jni_sig, jni_str};
use slint::android::AndroidApp;

const NAME: &str = "io.github.buechner.haloha.Home";
// Of `PackageManager`.
const ENABLED: i32 = 1;
const DISABLED: i32 = 2;
const DONT_KILL_APP: i32 = 1;

pub fn is_on(app: &AndroidApp) -> bool {
    let state = with(app, |env, activity| {
        let (manager, name) = names(env, activity)?;
        env.call_method(&manager, jni_str!("getComponentEnabledSetting"), jni_sig!("(Landroid/content/ComponentName;)I"), &[JValue::Object(&name)])?.i()
    });
    state.is_some_and(|state| state == ENABLED)
}

/// Afterwards, the system asks which home screen to use.
pub fn set(app: &AndroidApp, on: bool) {
    with(app, |env, activity| {
        let (manager, name) = names(env, activity)?;
        let state = if on { ENABLED } else { DISABLED };
        let values = [JValue::Object(&name), JValue::Int(state), JValue::Int(DONT_KILL_APP)];
        env.call_method(&manager, jni_str!("setComponentEnabledSetting"), jni_sig!("(Landroid/content/ComponentName;II)V"), &values)?;
        if on {
            let page = env.new_string("android.settings.HOME_SETTINGS")?;
            let intent = env.new_object(jni_str!("android/content/Intent"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&page)])?;
            env.call_method(activity, jni_str!("startActivity"), jni_sig!("(Landroid/content/Intent;)V"), &[JValue::Object(&intent)])?;
        }
        Ok(())
    });
}

fn names<'a>(env: &mut Env<'a>, activity: &JObject) -> Result<(JObject<'a>, JObject<'a>), Error> {
    let manager = env.call_method(activity, jni_str!("getPackageManager"), jni_sig!("()Landroid/content/pm/PackageManager;"), &[])?.l()?;
    let name = env.new_string(NAME)?;
    let values = [JValue::Object(activity), JValue::Object(&name)];
    let name = env.new_object(jni_str!("android/content/ComponentName"), jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"), &values)?;
    Ok((manager, name))
}

/// A device can lack such a page. Then nothing else happens.
fn with<T>(app: &AndroidApp, work: impl FnOnce(&mut Env, &JObject) -> Result<T, Error>) -> Option<T> {
    // Both pointers are valid as long as the app runs.
    let vm = JavaVM::singleton().unwrap_or_else(|_| unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) });
    let result = vm.attach_current_thread(|env| {
        let activity = app.activity_as_ptr().cast();
        let activity = unsafe { env.as_cast_raw::<jni::refs::Global<JObject>>(&activity)? };
        let result = work(env, activity.as_ref());
        if result.is_err() {
            env.exception_clear();
        }
        result
    });
    result.inspect_err(|error| eprintln!("The home screen did not change: {error}")).ok()
}
