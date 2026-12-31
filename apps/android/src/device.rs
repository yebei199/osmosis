//! 这台设备叫什么:别的设备上「在哪放」那张名单写的就是它。
//!
//! 桌面读 `/etc/hostname`,安卓上没有这个文件,不问系统的话每台都叫「device」。

use jni::JavaVM;
use jni::objects::{JObject, JString};

/// 把设备名报给 ui。问不到就不报,由那边兜底。
pub fn announce(app: &slint::android::AndroidApp) {
    if let Some(name) = name(app) {
        ui::set_device_name(name);
    }
}

/// 系统设置里用户起的设备名,没起过就是型号。两样都问不到是 `None`。
fn name(
    app: &slint::android::AndroidApp,
) -> Option<String> {
    // SAFETY:指针来自 android-activity 在 `android_main` 之前就拿到的 JavaVM,进程存续期间有效。
    let vm =
        unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(
        |env| -> jni::errors::Result<Option<String>> {
            // SAFETY:`activity_as_ptr` 是 android-activity 持有的全局引用,活得比这次调用长;
            // `JObject` 不会在 drop 时删它。
            let activity = unsafe {
                JObject::from_raw(
                    env,
                    app.activity_as_ptr().cast(),
                )
            };
            let resolver = env
                .call_method(
                    &activity,
                    jni::jni_str!("getContentResolver"),
                    jni::jni_sig!(
                        "()Landroid/content/ContentResolver;"
                    ),
                    &[],
                )?
                .l()?;
            let key = env.new_string("device_name")?;
            let chosen = env
                .call_static_method(
                    jni::jni_str!(
                        "android/provider/Settings$Global"
                    ),
                    jni::jni_str!("getString"),
                    jni::jni_sig!(
                        "(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;"
                    ),
                    &[(&resolver).into(), (&key).into()],
                )?
                .l()?;
            if let Some(name) = text(env, chosen)? {
                return Ok(Some(name));
            }
            let model = env
                .get_static_field(
                    jni::jni_str!("android/os/Build"),
                    jni::jni_str!("MODEL"),
                    jni::jni_sig!("Ljava/lang/String;"),
                )?
                .l()?;
            text(env, model)
        },
    )
    .unwrap_or_else(|err| {
        log::warn!("问不到设备名: {err}");
        None
    })
}

/// 一个 Java 字符串对象的内容;null 与空白是 `None`。
fn text(
    env: &mut jni::Env<'_>,
    object: JObject<'_>,
) -> jni::errors::Result<Option<String>> {
    if object.is_null() {
        return Ok(None);
    }
    let string = env.cast_local::<JString>(object)?;
    let text = string.try_to_string(env)?;
    let text = text.trim();
    Ok((!text.is_empty()).then(|| text.to_owned()))
}
