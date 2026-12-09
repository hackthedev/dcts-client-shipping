use crate::bridge::{exposed_names, SharedState};
#[cfg(desktop)]
use serde_json::{json, Value};
use tauri::{AppHandle, Url, WebviewUrl, WebviewWindowBuilder};
#[cfg(desktop)]
use tauri::{LogicalPosition, LogicalSize, Manager, WebviewWindow, WindowEvent};

pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
#[cfg(mobile)]
pub const RESUME_SCRIPT: &str = r#"(function () {
  try {
    if (typeof isLocal !== "function" || !isLocal()) return;
    if (typeof setUnreadChatsInNav === "function") setUnreadChatsInNav();
    var chatOpen = typeof getChatContentElement === "function" && getChatContentElement() && getChatContentElement().querySelector(".header");
    if (!chatOpen && typeof getSelectedNavEntry === "function" && getSelectedNavEntry() === getNavEntryElement(1)) renderMessages();
  } catch (e) { console.warn("resume refresh failed", e); }
})();"#;

#[cfg(desktop)]
const BOUNDS_KEY: &str = "window.bounds";

fn bridge_script() -> String {
    let names = serde_json::to_string(&exposed_names()).unwrap();
    include_str!("bridge.js").replace("__DCTS_NAMES__", &names)
}

#[cfg(desktop)]
fn open_external(url: &Url) {
    if matches!(url.scheme(), "http" | "https" | "mailto") {
        if let Err(e) = open::that_detached(url.as_str()) {
            log::error!("could not open {url}: {e}");
        }
    }
}

pub fn create_main(app: &AppHandle, state: &SharedState) -> tauri::Result<()> {
    let url = Url::parse(&state.local_server_url).expect("valid local url");

    let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
        .initialization_script(bridge_script())
        .devtools(true);

    #[cfg(windows)]
    let builder = builder.additional_browser_args(&crate::gpu::browser_args(state));

    #[cfg(desktop)]
    let builder = builder
        .title("DCTS")
        .inner_size(1080.0, 720.0)
        .user_agent(USER_AGENT)
        .disable_drag_drop_handler()
        .visible(false)
        .on_new_window(|url, _features| {
            open_external(&url);
            tauri::webview::NewWindowResponse::Deny
        })
        .on_document_title_changed(|win, title| {
            let _ = win.set_title(&title);
        });

    let win = builder.build()?;

    #[cfg(windows)]
    crate::webview_win::install(&win);
    #[cfg(target_os = "linux")]
    crate::media::enable(&win);

    #[cfg(desktop)]
    {
        restore_bounds(&win, state);
        let _ = win.show();
        register_bounds_persistence(&win, state.clone());
    }
    #[cfg(target_os = "android")]
    crate::gpu::apply(win.as_ref(), crate::gpu::enabled(state));
    #[cfg(mobile)]
    let _ = (win, state);
    Ok(())
}

#[cfg(desktop)]
fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}

#[cfg(desktop)]
fn restore_bounds(win: &WebviewWindow, state: &SharedState) {
    let bounds = {
        let store = state.store.lock().unwrap_or_else(|p| p.into_inner());
        store.get_setting(BOUNDS_KEY).cloned()
    };
    let Some(b) = bounds else { return };
    let scale = win.scale_factor().unwrap_or(1.0);

    let (dw, dh) = match (win.outer_size(), win.inner_size()) {
        (Ok(o), Ok(i)) => (
            (o.width as f64 - i.width as f64).max(0.0) / scale,
            (o.height as f64 - i.height as f64).max(0.0) / scale,
        ),
        _ => (0.0, 0.0),
    };
    if let (Some(w), Some(h)) = (num(&b, "width"), num(&b, "height")) {
        if w > 100.0 && h > 100.0 {
            let _ = win.set_size(LogicalSize::new(w - dw, h - dh));
        }
    }
    if let (Some(x), Some(y)) = (num(&b, "x"), num(&b, "y")) {
        if position_visible(win, x, y) {
            let _ = win.set_position(LogicalPosition::new(x, y));
        }
    }
    if b.get("maximized").and_then(|m| m.as_bool()) == Some(true) {
        let _ = win.maximize();
    }
}

#[cfg(desktop)]
fn position_visible(win: &WebviewWindow, x: f64, y: f64) -> bool {
    let Ok(monitors) = win.available_monitors() else {
        return true;
    };
    monitors.iter().any(|m| {
        let s = m.scale_factor();
        let p = m.position().to_logical::<f64>(s);
        let z = m.size().to_logical::<f64>(s);
        x + 100.0 > p.x && x < p.x + z.width - 50.0 && y >= p.y - 10.0 && y < p.y + z.height - 50.0
    })
}

#[cfg(desktop)]
fn current_bounds(win: &WebviewWindow) -> Option<Value> {
    let scale = win.scale_factor().ok()?;
    let pos = win.outer_position().ok()?.to_logical::<f64>(scale);
    let size = win.outer_size().ok()?.to_logical::<f64>(scale);
    Some(json!({
        "x": pos.x.round() as i64,
        "y": pos.y.round() as i64,
        "width": size.width.round() as i64,
        "height": size.height.round() as i64,
    }))
}

#[cfg(desktop)]
fn register_bounds_persistence(win: &WebviewWindow, state: SharedState) {
    let w = win.clone();
    win.on_window_event(move |ev| {
        if let WindowEvent::CloseRequested { .. } = ev {
            if w.is_minimized().unwrap_or(false) {
                return;
            }
            let maximized = w.is_maximized().unwrap_or(false);
            let mut store = state.store.lock().unwrap_or_else(|p| p.into_inner());
            let mut bounds = if maximized {
                store
                    .get_setting(BOUNDS_KEY)
                    .cloned()
                    .unwrap_or_else(|| json!({}))
            } else {
                match current_bounds(&w) {
                    Some(b) => b,
                    None => return,
                }
            };
            if let Value::Object(o) = &mut bounds {
                o.insert("maximized".into(), Value::Bool(maximized));
            }
            if let Err(e) = store.save_setting(BOUNDS_KEY, bounds) {
                log::error!("could not save window bounds: {e}");
            }
        }
    });
    let _ = win.app_handle();
}
