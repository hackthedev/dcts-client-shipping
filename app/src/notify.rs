#[cfg(desktop)]
use base64::Engine;
use serde_json::Value;
#[cfg(desktop)]
use std::time::Duration;
use tauri::AppHandle;

fn field(json: &Value, key: &str) -> Option<String> {
    match json.get(key) {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

#[cfg(desktop)]
async fn fetch_icon(http: &reqwest::Client, url: &str) -> Option<std::path::PathBuf> {
    let bytes: Vec<u8> = if let Some(rest) = url.strip_prefix("data:") {
        let (meta, data) = rest.split_once(',')?;
        if meta.ends_with(";base64") {
            base64::engine::general_purpose::STANDARD
                .decode(data.trim())
                .ok()?
        } else {
            data.as_bytes().to_vec()
        }
    } else {
        let res = http
            .get(url)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .ok()?;
        if !res.status().is_success() {
            return None;
        }
        res.bytes().await.ok()?.to_vec()
    };
    if bytes.is_empty() || bytes.len() > 10 * 1024 * 1024 {
        return None;
    }
    let ext = if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(b"GIF8") {
        "gif"
    } else {
        "jpg"
    };
    let name = format!("dcts-notification-{:x}.{ext}", fxhash(url));
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, &bytes).ok()?;
    Some(path)
}

#[cfg(desktop)]
fn fxhash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[cfg(desktop)]
pub async fn show(app: &AppHandle, http: &reqwest::Client, json: &Value) {
    let title = field(json, "title").unwrap_or_else(|| "dcts".into());
    let text = field(json, "text").unwrap_or_default();
    let icon = match field(json, "icon") {
        Some(u) => fetch_icon(http, &u).await,
        None => None,
    };
    let identifier = app.config().identifier.clone();

    let _ = tauri::async_runtime::spawn_blocking(move || {
        let mut n = notify_rust::Notification::new();
        n.summary(&title).body(&text).appname("DCTS Chat");
        if let Some(p) = &icon {
            #[cfg(windows)]
            {
                n.image_path(&p.to_string_lossy());
            }
            #[cfg(not(windows))]
            {
                n.icon(&p.to_string_lossy());
            }
        }
        #[cfg(windows)]
        {
            n.app_id(&windows_app_id(&identifier));
        }
        #[cfg(not(windows))]
        let _ = identifier;
        if let Err(e) = n.show() {
            log::error!("notification failed: {e}");
        }
    })
    .await;
}

#[cfg(windows)]
fn windows_app_id(identifier: &str) -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    let dev = exe
        .parent()
        .map(|p| {
            let s = p.to_string_lossy().replace('\\', "/");
            s.ends_with("/target/debug") || s.ends_with("/target/release")
        })
        .unwrap_or(true);
    if dev {
        "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe".into()
    } else {
        identifier.to_string()
    }
}

#[cfg(mobile)]
pub async fn show(app: &AppHandle, _http: &reqwest::Client, json: &Value) {
    let title = field(json, "title").unwrap_or_else(|| "dcts".into());
    let text = field(json, "text").unwrap_or_default();
    show_plain(app, &title, &text);
}

#[cfg(target_os = "android")]
pub fn show_plain(_app: &AppHandle, title: &str, text: &str) {
    if let Err(e) = android_notify(title, text) {
        log::error!("notification failed: {e}");
    }
}

#[cfg(target_os = "android")]
fn android_notify(title: &str, text: &str) -> Result<(), String> {
    call_static_java(
        "com.dcts.client.InboxService",
        "notifyMessage",
        &[title, text],
    )
}

#[cfg(target_os = "android")]
pub(crate) fn call_static_java(class: &str, method: &str, args: &[&str]) -> Result<(), String> {
    use jni::objects::{JClass, JObject, JValue};
    let ctx = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let context = unsafe { JObject::from_raw(ctx.context().cast()) };

    let result = (|| -> jni::errors::Result<()> {
        let loader = env
            .call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
            .l()?;
        let name = env.new_string(class)?;
        let class: JClass = env
            .call_method(
                &loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&name)],
            )?
            .l()?
            .into();
        let mut strings = Vec::with_capacity(args.len());
        for a in args {
            strings.push(env.new_string(a)?);
        }
        let mut values = vec![JValue::Object(&context)];
        values.extend(strings.iter().map(|s| JValue::Object(s)));
        let sig = format!(
            "(Landroid/content/Context;{})V",
            "Ljava/lang/String;".repeat(args.len())
        );
        env.call_static_method(&class, method, sig, &values)?;
        Ok(())
    })();
    if result.is_err() && env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    result.map_err(|e| e.to_string())
}

#[cfg(target_os = "ios")]
pub fn show_plain(app: &AppHandle, title: &str, text: &str) {
    use tauri_plugin_notification::{NotificationExt, PermissionState};
    let n = app.notification();
    if !matches!(n.permission_state(), Ok(PermissionState::Granted)) {
        log::warn!("notification permission not granted");
        return;
    }
    if let Err(e) = n.builder().title(title).body(text).show() {
        log::error!("notification failed: {e}");
    }
}
