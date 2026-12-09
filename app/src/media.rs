use tauri::webview::{PermissionKind, PermissionResponse};

pub fn permission(kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::Microphone | PermissionKind::Camera | PermissionKind::DisplayCapture => {
            PermissionResponse::Allow
        }
        _ => PermissionResponse::Default,
    }
}

#[cfg(windows)]
pub const BROWSER_ARGS: &str = "--autoplay-policy=no-user-gesture-required";

#[cfg(target_os = "linux")]
pub fn enable(win: &tauri::WebviewWindow) {
    let res = win.with_webview(|wv| {
        use webkit2gtk::{SettingsExt, WebViewExt};
        if let Some(settings) = wv.inner().settings() {
            settings.set_enable_media_stream(true);
            settings.set_enable_webrtc(true);
            settings.set_enable_mediasource(true);
            settings.set_media_playback_requires_user_gesture(false);
        }
    });
    if let Err(e) = res {
        log::warn!("could not enable WebRTC: {e}");
    }
}
