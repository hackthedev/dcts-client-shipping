use crate::bridge::{lock, SharedState};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};

const KEY: &str = "autoUpdate";
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

pub const SUPPORTED: bool = cfg!(any(desktop, target_os = "android"));

#[cfg(desktop)]
type Pending = (tauri_plugin_updater::Update, Vec<u8>);
#[cfg(target_os = "android")]
type Pending = (String, String);
#[cfg(target_os = "ios")]
type Pending = String;

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

fn pending() -> std::sync::MutexGuard<'static, Option<Pending>> {
    PENDING.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn enabled(state: &SharedState) -> bool {
    lock(state)
        .get_setting(KEY)
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
}

pub fn set_enabled(state: &SharedState, on: bool) -> Result<(), String> {
    lock(state).save_setting(KEY, Value::Bool(on))
}

fn pending_version() -> Option<String> {
    #[cfg(desktop)]
    return pending().as_ref().map(|(u, _)| u.version.clone());
    #[cfg(target_os = "android")]
    return pending().as_ref().map(|(v, _)| v.clone());
    #[cfg(target_os = "ios")]
    return pending().clone();
}

pub fn status(app: &AppHandle, state: &SharedState) -> Value {
    json!({
        "supported": SUPPORTED,
        "enabled": enabled(state),
        "version": app.package_info().version.to_string(),
        "available": pending_version(),
    })
}

fn notify_ui(app: &AppHandle, version: &str) {
    if let Some(win) = app.get_webview_window("main") {
        let v = serde_json::to_string(version).unwrap_or_default();
        let _ = win.eval(format!(
            "typeof showClientUpdatePrompt === 'function' && showClientUpdatePrompt({v})"
        ));
    }
}

pub fn start(app: AppHandle, state: SharedState) {
    if !SUPPORTED {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            run_check(&app, &state).await;
            tokio::time::sleep(INTERVAL).await;
        }
    });
}

pub fn check_soon(app: AppHandle, state: SharedState) {
    if SUPPORTED {
        tauri::async_runtime::spawn(async move { run_check(&app, &state).await });
    }
}

async fn run_check(app: &AppHandle, state: &SharedState) {
    if !enabled(state) || pending_version().is_some() {
        return;
    }
    match check(app, state).await {
        Ok(Some(v)) => {
            log::info!("update {v} is ready");
            notify_ui(app, &v);
        }
        Ok(None) => {}
        Err(e) => log::warn!("update check failed: {e}"),
    }
}

#[cfg(desktop)]
async fn check(app: &AppHandle, _state: &SharedState) -> Result<Option<String>, String> {
    use tauri_plugin_updater::UpdaterExt;
    let update = app
        .updater()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?;
    let Some(update) = update else {
        return Ok(None);
    };
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
    let version = update.version.clone();
    *pending() = Some((update, bytes));
    Ok(Some(version))
}

#[cfg(desktop)]
pub async fn install_now(app: &AppHandle, _state: &SharedState) -> Result<(), String> {
    let Some((update, bytes)) = pending().take() else {
        return Err("no update available".into());
    };
    update.install(bytes).map_err(|e| e.to_string())?;
    app.restart();
}

#[cfg(desktop)]
pub fn install_on_exit() {
    if let Some((update, bytes)) = pending().take() {
        log::info!("installing update {}", update.version);
        if let Err(e) = update.install(bytes) {
            log::error!("could not install update: {e}");
        }
    }
}

#[cfg(target_os = "android")]
const RELEASES: &str =
    "https://api.github.com/repos/hackthedev/dcts-client-shipping/releases/latest";

#[cfg(any(target_os = "android", test))]
fn parse_version(v: &str) -> Vec<u64> {
    v.trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .split('.')
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

#[cfg(any(target_os = "android", test))]
fn is_newer(remote: &str, local: &str) -> bool {
    let (mut r, mut l) = (parse_version(remote), parse_version(local));
    let n = r.len().max(l.len());
    r.resize(n, 0);
    l.resize(n, 0);
    r > l
}

#[cfg(target_os = "android")]
async fn check(app: &AppHandle, state: &SharedState) -> Result<Option<String>, String> {
    let release: Value = state
        .http
        .get(RELEASES)
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let tag = release["tag_name"].as_str().unwrap_or_default();
    let local = app.package_info().version.to_string();
    if tag.is_empty() || !is_newer(tag, &local) {
        return Ok(None);
    }
    let url = release["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["browser_download_url"].as_str())
        .find(|u| u.ends_with(".apk"))
        .ok_or("the release has no APK")?
        .to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    *pending() = Some((version.clone(), url));
    Ok(Some(version))
}

#[cfg(target_os = "android")]
pub async fn install_now(app: &AppHandle, state: &SharedState) -> Result<(), String> {
    let Some((_, url)) = pending().clone() else {
        return Err("no update available".into());
    };
    let bytes = state
        .http
        .get(&url)
        .timeout(Duration::from_secs(300))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("dcts-update.apk");
    std::fs::write(&file, &bytes).map_err(|e| e.to_string())?;
    crate::notify::call_static_java(
        "com.dcts.client.Updater",
        "installApk",
        &[&file.to_string_lossy()],
    )
}

#[cfg(target_os = "ios")]
async fn check(_app: &AppHandle, _state: &SharedState) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(target_os = "ios")]
pub async fn install_now(_app: &AppHandle, _state: &SharedState) -> Result<(), String> {
    Err("updates are not supported on iOS".into())
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn versions() {
        assert!(is_newer("v1.0.4", "1.0.3"));
        assert!(is_newer("1.1", "1.0.9"));
        assert!(!is_newer("v1.0.3", "1.0.3"));
        assert!(!is_newer("1.0.2", "1.0.10"));
    }
}
