use crate::bridge::{lock, SharedState};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

const KEY: &str = "autoUpdate";
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

type Pending = (Update, Vec<u8>);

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
    pending().as_ref().map(|(u, _)| u.version.clone())
}

pub fn status(app: &AppHandle, state: &SharedState) -> Value {
    json!({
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
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            run_check(&app, &state).await;
            tokio::time::sleep(INTERVAL).await;
        }
    });
}

pub fn check_soon(app: AppHandle, state: SharedState) {
    tauri::async_runtime::spawn(async move { run_check(&app, &state).await });
}

async fn run_check(app: &AppHandle, state: &SharedState) {
    if !enabled(state) || pending_version().is_some() {
        return;
    }
    match check(app).await {
        Ok(Some(v)) => {
            log::info!("update {v} is ready");
            notify_ui(app, &v);
        }
        Ok(None) => {}
        Err(e) => log::warn!("update check failed: {e}"),
    }
}

async fn check(app: &AppHandle) -> Result<Option<String>, String> {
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

pub fn install_now(app: &AppHandle) -> Result<(), String> {
    let Some((update, bytes)) = pending().take() else {
        return Err("no update available".into());
    };
    update.install(bytes).map_err(|e| e.to_string())?;
    app.restart();
}

pub fn install_on_exit() {
    if let Some((update, bytes)) = pending().take() {
        log::info!("installing update {}", update.version);
        if let Err(e) = update.install(bytes) {
            log::error!("could not install update: {e}");
        }
    }
}
