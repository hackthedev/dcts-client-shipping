use crate::crypto::{self, Signer};
use crate::jsjson::{self, js_len, truthy};
use crate::store::{id_string, Store};
use serde::Serialize;
use serde_json::{Map, Value};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Url, Webview};

pub struct AppState {
    pub store: Mutex<Store>,
    pub signer: Signer,
    pub local_server_url: String,
    pub http: reqwest::Client,
}

pub type SharedState = Arc<AppState>;

pub const EXPOSED: &[&str] = &[
    "DecryptData",
    "DeleteChat",
    "DeleteFavGif",
    "DeleteServer",
    "DeleteSession",
    "EncryptData",
    "ExportKey",
    "ExportProfile",
    "FetchInbox",
    "GenerateGid",
    "GetAlias",
    "GetChat",
    "GetChatLastMessage",
    "GetChatMessage",
    "GetChatMessages",
    "GetChats",
    "GetHardwareAcceleration",
    "GetHomeServer",
    "GetLastOnline",
    "GetLocalServerAddress",
    "GetNickname",
    "GetPublicKey",
    "GetServer",
    "GetServers",
    "GetSession",
    "GetSignature",
    "GetStoredFavGifs",
    "GetUnreadChats",
    "GetUpdateStatus",
    "GetUserBanner",
    "GetUserConsistentSettings",
    "GetUserIcon",
    "InstallUpdate",
    "NavigateHome",
    "RestartApp",
    "SaveChat",
    "SaveChatMessage",
    "SaveServer",
    "SaveSession",
    "SetAlias",
    "SetAutoUpdate",
    "SetHardwareAcceleration",
    "SetHomeServer",
    "SetLastOnline",
    "SetNickname",
    "SetSignature",
    "SetUserBanner",
    "SetUserConsistentSettings",
    "SetUserIcon",
    "ShowNotification",
    "SignJson",
    "SignString",
    "StoreFavGif",
    "VerifyJson",
    "VerifyString",
    "devserver",
];

const DESKTOP_ONLY: &[&str] = &[
    "GetUpdateStatus",
    "InstallUpdate",
    "RestartApp",
    "SetAutoUpdate",
];

pub fn is_exposed(name: &str) -> bool {
    EXPOSED.contains(&name) && (cfg!(desktop) || !DESKTOP_ONLY.contains(&name))
}

pub fn exposed_names() -> Vec<&'static str> {
    EXPOSED.iter().copied().filter(|n| is_exposed(n)).collect()
}

const REMOTE_ALLOWED: &[&str] = &[
    "DecryptData",
    "DeleteFavGif",
    "EncryptData",
    "GenerateGid",
    "GetAlias",
    "GetHomeServer",
    "GetLocalServerAddress",
    "GetNickname",
    "GetPublicKey",
    "GetServer",
    "GetServers",
    "GetSignature",
    "GetStoredFavGifs",
    "GetUserBanner",
    "GetUserConsistentSettings",
    "GetUserIcon",
    "NavigateHome",
    "SaveServer",
    "SetNickname",
    "SetUserBanner",
    "SetUserIcon",
    "ShowNotification",
    "SignJson",
    "SignString",
    "StoreFavGif",
    "VerifyJson",
    "VerifyString",
];

#[derive(Serialize)]
#[serde(untagged)]
pub enum JsRet {
    Undefined { u: bool },
    Value { v: Value },
}

fn ret_undef() -> std::result::Result<JsRet, String> {
    Ok(JsRet::Undefined { u: true })
}
fn val(v: Value) -> std::result::Result<JsRet, String> {
    Ok(JsRet::Value { v })
}

struct Args {
    vals: Vec<Option<Value>>,
}

impl Args {
    fn new(args: Vec<Value>, undef: Vec<usize>) -> Self {
        let vals = args
            .into_iter()
            .enumerate()
            .map(|(i, v)| if undef.contains(&i) { None } else { Some(v) })
            .collect();
        Self { vals }
    }
    fn get(&self, i: usize) -> Option<&Value> {
        self.vals.get(i).and_then(|v| v.as_ref())
    }
    fn take(&mut self, i: usize) -> Option<Value> {
        self.vals.get_mut(i).and_then(|v| v.take())
    }
    fn truthy(&self, i: usize) -> bool {
        truthy(self.get(i))
    }
    fn string(&self, i: usize, what: &str) -> std::result::Result<String, String> {
        match self.get(i) {
            Some(Value::String(s)) => Ok(s.clone()),
            other => Err(format!(
                "The \"{what}\" argument must be of type string. Received {}",
                describe(other)
            )),
        }
    }
    fn id(&self, i: usize) -> Option<String> {
        id_string(self.get(i))
    }
}

fn describe(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::Bool(b)) => format!("type boolean ({b})"),
        Some(Value::Number(n)) => format!("type number ({n})"),
        Some(Value::String(s)) => format!("type string ('{s}')"),
        Some(Value::Array(_)) => "an instance of Array".into(),
        Some(Value::Object(_)) => "an instance of Object".into(),
    }
}

fn origin_of(url: &Url) -> String {
    url.origin().ascii_serialization()
}

pub fn is_local_url(state: &AppState, url: &Url) -> bool {
    match Url::parse(&state.local_server_url) {
        Ok(local) => origin_of(&local) == origin_of(url),
        Err(_) => false,
    }
}

#[tauri::command]
pub async fn dcts_call(
    app: AppHandle,
    webview: Webview,
    state: tauri::State<'_, SharedState>,
    name: String,
    args: Vec<Value>,
    undef: Option<Vec<usize>>,
) -> std::result::Result<JsRet, String> {
    let state: SharedState = state.inner().clone();
    let url = webview.url().map_err(|e| e.to_string())?;
    let local = is_local_url(&state, &url);

    if name == "__qr_svg" {
        if !local {
            return Err("not allowed".into());
        }
        let text = args
            .first()
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        return val(Value::String(qr_svg(&text)?));
    }

    if !is_exposed(&name) {
        return Err(format!("window.dcts.{name} is not a function"));
    }
    if !local && !REMOTE_ALLOWED.contains(&name.as_str()) {
        log::warn!(
            "blocked window.dcts.{name} from remote origin {}",
            origin_of(&url)
        );
        return Err(format!(
            "{name} is only available to the local DCTS client UI"
        ));
    }

    let args = Args::new(args, undef.unwrap_or_default());

    match name.as_str() {
        "FetchInbox" => return fetch_inbox(&state, args).await,
        "ShowNotification" => {
            let json = args.get(0).cloned().unwrap_or(Value::Null);
            crate::notify::show(&app, &state.http, &json).await;
            return ret_undef();
        }
        "NavigateHome" => {
            navigate(&webview, &state.local_server_url)?;
            return ret_undef();
        }
        "devserver" => {
            navigate(&webview, "http://localhost:2051")?;
            return ret_undef();
        }
        "GetHardwareAcceleration" => return val(crate::gpu::status(&state)),
        "SetHardwareAcceleration" => {
            let on = match args.get(0) {
                Some(Value::Bool(b)) => *b,
                _ => return Err("Bool not set".into()),
            };
            crate::gpu::set(&state, on)?;
            #[cfg(target_os = "android")]
            crate::gpu::apply(&webview, on);
            return val(crate::gpu::status(&state));
        }
        #[cfg(desktop)]
        "GetUpdateStatus" => return val(crate::updater::status(&app, &state)),
        #[cfg(desktop)]
        "SetAutoUpdate" => {
            let on = match args.get(0) {
                Some(Value::Bool(b)) => *b,
                _ => return Err("Bool not set".into()),
            };
            crate::updater::set_enabled(&state, on)?;
            if on {
                crate::updater::check_soon(app.clone(), state.clone());
            }
            return val(crate::updater::status(&app, &state));
        }
        #[cfg(desktop)]
        "InstallUpdate" => {
            crate::updater::install_now(&app)?;
            return ret_undef();
        }
        #[cfg(desktop)]
        "RestartApp" => app.restart(),
        _ => {}
    }

    let st = state.clone();
    let name2 = name.clone();
    tauri::async_runtime::spawn_blocking(move || dispatch_sync(&st, &name2, args))
        .await
        .map_err(|e| e.to_string())?
}

fn navigate(webview: &Webview, url: &str) -> std::result::Result<(), String> {
    let url = Url::parse(url).map_err(|e| e.to_string())?;
    webview.navigate(url).map_err(|e| e.to_string())
}

pub(crate) fn lock(state: &AppState) -> std::sync::MutexGuard<'_, Store> {
    state.store.lock().unwrap_or_else(|p| p.into_inner())
}

fn dispatch_sync(state: &AppState, name: &str, mut a: Args) -> std::result::Result<JsRet, String> {
    let signer = &state.signer;
    match name {
        "DecryptData" => {
            let labels = ["method", "encKey", "iv", "tag", "ciphertext"];
            for (i, l) in labels.iter().enumerate() {
                if !a.truthy(i) {
                    return Err(format!("DecryptData: No {l} specified"));
                }
            }
            let mut env = Map::new();
            for (i, l) in labels.iter().enumerate() {
                env.insert((*l).into(), a.get(i).cloned().unwrap_or(Value::Null));
            }
            val(signer.decrypt(&env, None)?)
        }
        "EncryptData" => {
            if !a.truthy(0) {
                return Err("No data provided".into());
            }
            if !a.truthy(1) {
                return Err("No keyOrPass provided".into());
            }
            let key = a.string(1, "password")?;
            val(crypto::encrypt(a.get(0).unwrap(), &key)?)
        }
        "ExportKey" => {
            let ok = matches!(a.get(0), Some(Value::String(s)) if js_len(s) >= 24);
            if !ok {
                return Err("Export code is not secure enough!".into());
            }
            let code = a.string(0, "code")?;
            let pk = signer.get_private_key()?;
            val(crypto::encrypt(&Value::String(pk), &code)?)
        }
        "ExportProfile" => {
            if !a.truthy(0) {
                return Err("No server public key provided".into());
            }
            let empty = match a.get(1) {
                None => true,
                Some(v) if !truthy(Some(v)) => true,
                Some(Value::String(s)) => s.trim() == "{}",
                _ => false,
            };
            if empty {
                return Err("No profile json provided".into());
            }
            let gid = crypto::generate_gid(&a.string(0, "publicKey")?);
            log::info!("{gid}");
            ret_undef()
        }
        "GenerateGid" => match a.get(0) {
            Some(Value::String(s)) => val(Value::String(crypto::generate_gid(s))),
            other => Err(format!(
                "Cannot read properties of {} (reading 'length')",
                describe(other)
            )),
        },
        "GetPublicKey" => val(Value::String(signer.get_public_key()?)),
        "SignJson" => {
            let mut json = a.take(0).ok_or_else(|| "target required".to_string())?;
            signer.sign_json(&mut json)?;
            val(json)
        }
        "SignString" => {
            let text = a.string(0, "data")?;
            val(Value::String(signer.sign_string(&text)?))
        }
        "VerifyJson" => {
            let target = a.get(0).ok_or_else(|| "target required".to_string())?;
            val(crypto::verify_json(target, a.get(1))?)
        }
        "VerifyString" => {
            let text = a.string(0, "data")?;
            let sig = a
                .get(1)
                .map(|v| jsjson::js_string(Some(v)))
                .unwrap_or_default();
            let key = match a.get(2) {
                Some(Value::String(s)) => s.clone(),
                _ => return val(Value::Bool(false)),
            };
            val(Value::Bool(crypto::verify_bytes(
                text.as_bytes(),
                &sig,
                &key,
            )))
        }

        "DeleteChat" => {
            let id = a
                .id(0)
                .filter(|s| !s.is_empty())
                .ok_or("chatId must be provided")?;
            val(Value::Bool(lock(state).delete_chat(&id)?))
        }
        "GetChat" => {
            let id = a
                .id(0)
                .filter(|s| !s.is_empty())
                .ok_or("chatId must be provided")?;
            val(lock(state).get_chat(&id)?)
        }
        "GetChatLastMessage" => {
            let id = a
                .id(0)
                .filter(|s| !s.is_empty())
                .ok_or("No chatId for getting the chat message")?;
            val(lock(state).get_chat_last_message(&id)?)
        }
        "GetChatMessage" => {
            let id = a
                .id(0)
                .filter(|s| !s.is_empty())
                .ok_or("No chatId for getting the chat message")?;
            let mid = a
                .id(1)
                .filter(|s| !s.is_empty())
                .ok_or("No messageId for getting the chat message")?;
            val(lock(state).get_message(&id, &mid)?)
        }
        "GetChatMessages" => {
            let id = a
                .id(0)
                .filter(|s| !s.is_empty())
                .ok_or("No chatId for getting the chat messages")?;
            val(lock(state).get_messages(&id, a.get(1), a.get(2))?)
        }
        "GetChats" => val(lock(state).get_chats()?),
        "GetUnreadChats" => val(lock(state).get_chats_unread()?),
        "SaveChat" => {
            let id = a
                .id(0)
                .filter(|s| !s.is_empty())
                .ok_or("chatId is required")?;
            if !a.truthy(1) {
                return Err("data is required".into());
            }
            let data = a.take(1).unwrap();
            lock(state).save_chat(&id, data)?;
            ret_undef()
        }
        "SaveChatMessage" => {
            let has_keys = match a.get(1) {
                Some(Value::Object(o)) => !o.is_empty(),
                Some(Value::Array(x)) => !x.is_empty(),
                Some(Value::String(s)) => !s.is_empty(),
                _ => false,
            };
            if !has_keys {
                return Err("No data provided for saving the chat message".into());
            }
            let id = a
                .id(0)
                .filter(|s| !s.is_empty())
                .ok_or("No chat id for saving the chat message")?;
            let mid = a.get(1).and_then(|d| d.get("messageId")).cloned();
            if !truthy(mid.as_ref()) {
                return Err("No message id provided for saving the chat message".into());
            }
            let mid = id_string(mid.as_ref()).unwrap();
            let data = a.take(1).unwrap();
            lock(state).save_message(&id, &mid, data)?;
            ret_undef()
        }

        "DeleteServer" => {
            if let Some(id) = a.id(0) {
                lock(state).delete_server(&id)?;
            }
            ret_undef()
        }
        "GetServer" => match a.id(0) {
            Some(id) => val(lock(state).get_server(&id)),
            None => val(Value::Null),
        },
        "GetServers" => val(lock(state).get_servers()?),
        "SaveServer" => {
            let id = a.id(0).filter(|s| !s.is_empty()).ok_or("id is required")?;
            lock(state).save_server(&id, a.get(1), None)?;
            ret_undef()
        }
        "GetHomeServer" => {
            let hs = lock(state).get_home_server();
            val(if hs.is_null() {
                Value::String("chat.dcts.community".into())
            } else {
                hs
            })
        }
        "SetHomeServer" => {
            if let Some(Value::String(s)) = a.get(0) {
                if s.trim().is_empty() {
                    return Err("No address provided".into());
                }
            }
            if !a.truthy(0) {
                return Err("address is required".into());
            }
            lock(state).set_home_server(a.take(0).unwrap())?;
            ret_undef()
        }

        "DeleteSession" => {
            if let Some(id) = a.id(0) {
                lock(state).delete_session(&id)?;
            }
            ret_undef()
        }
        "GetSession" => match a.id(0) {
            Some(id) => val(lock(state).get_session(&id)),
            None => val(Value::Null),
        },
        "SaveSession" => {
            let id = a.id(0).filter(|s| !s.is_empty()).ok_or("id is required")?;
            let session = a.take(1).unwrap_or(Value::Null);
            lock(state).save_session(&id, session)?;
            ret_undef()
        }

        "DeleteFavGif" => {
            let url = a.string(0, "gifUrl")?;
            lock(state).delete_fav_gif(&url)?;
            ret_undef()
        }
        "GetStoredFavGifs" => val(Value::Array(lock(state).get_fav_gifs()?)),
        "StoreFavGif" => {
            let url = a.string(0, "gifUrl")?;
            lock(state).save_fav_gif(&url, a.get(1))?;
            ret_undef()
        }

        "GetAlias" => val(lock(state).user_get("alias")),
        "GetNickname" => val(lock(state).user_get("nickname")),
        "GetSignature" => val(lock(state).user_get("signature")),
        "GetUserBanner" => val(lock(state).user_get("banner")),
        "GetUserIcon" => val(lock(state).user_get("icon")),
        "GetUserConsistentSettings" => {
            let v = lock(state).user_get("consistent");
            val(if v.is_null() { Value::Bool(true) } else { v })
        }
        "SetAlias" | "SetNickname" | "SetSignature" | "SetUserBanner" | "SetUserIcon" => {
            let (key, err) = match name {
                "SetAlias" => ("alias", "Nickname wasnt set"),
                "SetNickname" => ("nickname", "Nickname wasnt set"),
                "SetSignature" => ("signature", "signatureHTML wasnt set"),
                "SetUserBanner" => ("banner", "Icon wasnt set"),
                _ => ("icon", "Icon wasnt set"),
            };
            let v = a.take(0).ok_or(err)?;
            lock(state).user_set(key, v)?;
            ret_undef()
        }
        "SetUserConsistentSettings" => match a.get(0) {
            Some(Value::Bool(b)) => {
                lock(state).user_set("consistent", Value::Bool(*b))?;
                ret_undef()
            }
            _ => Err("Bool not set".into()),
        },
        "GetLastOnline" => val(lock(state).get_last_online()),
        "SetLastOnline" => {
            let ts = if a.truthy(0) {
                a.take(0).unwrap()
            } else {
                Value::from(crate::store::now_ms())
            };
            lock(state).set_last_online(ts)?;
            ret_undef()
        }
        "GetLocalServerAddress" => val(Value::String(state.local_server_url.clone())),

        other => Err(format!("window.dcts.{other} is not a function")),
    }
}

pub(crate) fn protocol_for(host: &str) -> &'static str {
    let h = host.to_lowercase();
    if h.contains("localhost") || h.starts_with("127.") {
        "http"
    } else {
        "https"
    }
}

async fn fetch_inbox(state: &SharedState, a: Args) -> std::result::Result<JsRet, String> {
    let host = a.id(0).unwrap_or_else(|| "undefined".into());
    let session = lock(state).get_session(&host);
    match crate::background::fetch_server_inbox(state, &host, session).await {
        Ok(Some(v)) => val(v),
        Ok(None) => val(Value::Null),
        Err(e) => {
            log::error!("FetchInbox {host}: {e}");
            val(Value::Null)
        }
    }
}

fn qr_svg(text: &str) -> std::result::Result<String, String> {
    use qrcode::render::svg;
    use qrcode::{EcLevel, QrCode};
    let code = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::L)
        .map_err(|e| e.to_string())?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(256, 256)
        .quiet_zone(true)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build())
}
