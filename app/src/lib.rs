pub mod background;
pub mod bridge;
pub mod crypto;
mod gpu;
pub mod jsjson;
mod localserver;
mod media;
mod notify;
pub mod sio;
pub mod store;
#[cfg(desktop)]
mod updater;
#[cfg(windows)]
mod webview_win;
mod window;

use bridge::{AppState, SharedState};
use std::sync::{Arc, Mutex};
use tauri::Manager;

#[cfg(not(target_os = "android"))]
struct StderrLogger;
#[cfg(not(target_os = "android"))]
impl log::Log for StderrLogger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) && r.target().starts_with("dcts_client") {
            eprintln!("[{}] {}", r.level(), r.args());
        }
    }
    fn flush(&self) {}
}
#[cfg(not(target_os = "android"))]
static LOGGER: StderrLogger = StderrLogger;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(not(target_os = "android"))]
    let _ = log::set_logger(&LOGGER).map(|_| log::set_max_level(log::LevelFilter::Info));
    #[cfg(target_os = "android")]
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("dcts")
            .with_filter(
                android_logger::FilterBuilder::new()
                    .parse("dcts_client_lib=info")
                    .build(),
            ),
    );

    let builder =
        tauri::Builder::default().on_permission_request(|_, kind| media::permission(kind));
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_notification::init());

    #[cfg(mobile)]
    let in_background = Arc::new(std::sync::atomic::AtomicBool::new(false));
    #[cfg(mobile)]
    let builder = {
        let flag = in_background.clone();
        builder.on_window_event(move |window, event| {
            use std::sync::atomic::Ordering;
            match event {
                tauri::WindowEvent::Suspended => {
                    log::info!("app suspended: background sync on");
                    flag.store(true, Ordering::Relaxed)
                }
                tauri::WindowEvent::Resumed => {
                    log::info!("app resumed: background sync off");
                    flag.store(false, Ordering::Relaxed);
                    if let Some(wv) = window.app_handle().get_webview_window("main") {
                        let _ = wv.eval(window::RESUME_SCRIPT);
                    }
                }
                _ => {}
            }
        })
    };

    builder
        .invoke_handler(tauri::generate_handler![bridge::dcts_call])
        .setup(move |app| {
            let app_data_dir = match std::env::var_os("DCTS_DATA_DIR") {
                Some(dir) if !dir.is_empty() => std::path::PathBuf::from(dir),
                #[cfg(desktop)]
                _ => app.path().document_dir()?.join("dcts"),
                #[cfg(mobile)]
                _ => app.path().app_data_dir()?.join("dcts"),
            };
            std::fs::create_dir_all(app_data_dir.join("profiles"))?;

            let store = store::Store::init(app_data_dir.clone()).map_err(std::io::Error::other)?;
            let signer = crypto::Signer::new(app_data_dir.join("privatekey.json"));
            let local_server_url = localserver::start(app.handle())?;
            log::info!("local UI served at {local_server_url}");

            let http = reqwest::Client::builder()
                .user_agent(window::USER_AGENT)
                .build()
                .map_err(std::io::Error::other)?;

            let state: SharedState = Arc::new(AppState {
                store: Mutex::new(store),
                signer,
                local_server_url,
                http,
            });
            app.manage(state.clone());

            let warm = state.clone();
            std::thread::spawn(move || {
                if let Err(e) = warm.signer.get_public_key() {
                    log::error!("could not load/create key pair: {e}");
                }
            });

            gpu::prepare(&state);
            window::create_main(app.handle(), &state)?;
            #[cfg(desktop)]
            updater::start(app.handle().clone(), state.clone());

            #[cfg(mobile)]
            background::start_loop(app.handle().clone(), state.clone(), in_background.clone());

            #[cfg(mobile)]
            {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    use tauri_plugin_notification::{NotificationExt, PermissionState};
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    let n = handle.notification();
                    if !matches!(n.permission_state(), Ok(PermissionState::Granted)) {
                        let _ = n.request_permission();
                    }
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building DCTS")
        .run(|_app, _event| {
            #[cfg(desktop)]
            if let tauri::RunEvent::Exit = _event {
                updater::install_on_exit();
            }
            #[cfg(target_os = "android")]
            if let tauri::RunEvent::ExitRequested { api, code, .. } = _event {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
