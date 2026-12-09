use crate::bridge::{lock, AppState};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};

const KEY: &str = "hardwareAcceleration";

const SUPPORTED: bool = cfg!(any(windows, target_os = "linux", target_os = "android"));
const LIVE: bool = cfg!(target_os = "android");

static AT_START: AtomicBool = AtomicBool::new(true);

pub fn enabled(state: &AppState) -> bool {
    lock(state)
        .get_setting(KEY)
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
}

pub fn set(state: &AppState, on: bool) -> Result<(), String> {
    lock(state).save_setting(KEY, Value::Bool(on))
}

pub fn status(state: &AppState) -> Value {
    let on = enabled(state);
    json!({
        "enabled": on,
        "supported": SUPPORTED,
        "restartRequired": SUPPORTED && !LIVE && on != AT_START.load(Ordering::Relaxed),
    })
}

pub fn prepare(state: &AppState) {
    let on = enabled(state);
    AT_START.store(on, Ordering::Relaxed);
    if on {
        return;
    }
    log::info!("hardware acceleration disabled");
    #[cfg(target_os = "linux")]
    {
        std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

#[cfg(windows)]
pub fn browser_args(state: &AppState) -> String {
    let mut args = format!(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection {}",
        crate::media::BROWSER_ARGS
    );
    if !enabled(state) {
        args.push_str(" --disable-gpu --disable-gpu-compositing");
    }
    args
}

#[cfg(target_os = "android")]
pub fn apply<R: tauri::Runtime>(webview: &tauri::Webview<R>, on: bool) {
    use jni::objects::{JObject, JValue};
    let res = webview.with_webview(move |wv| {
        wv.jni_handle().exec(move |env, _activity, view| {
            let layer = if on { 0 } else { 1 };
            let r = env.call_method(
                view,
                "setLayerType",
                "(ILandroid/graphics/Paint;)V",
                &[JValue::Int(layer), JValue::Object(&JObject::null())],
            );
            if r.is_err() {
                let _ = env.exception_clear();
                log::warn!("could not change the web view layer type");
            }
        });
    });
    if let Err(e) = res {
        log::warn!("could not apply hardware acceleration setting: {e}");
    }
}
