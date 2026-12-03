use crate::bridge::{lock, protocol_for, AppState};
use crate::crypto;
use crate::jsjson;
use crate::sio::SioClient;
use serde_json::{json, Map, Value};
use std::time::Duration;

const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_HOME: &str = "chat.dcts.community";

#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub title: String,
    pub text: String,
}

fn base_url(host: &str) -> String {
    format!("{}://{}", protocol_for(host), host)
}

async fn post_json(state: &AppState, url: &str, body: &Value) -> Result<(u16, Value), String> {
    let res = state
        .http
        .post(url)
        .header("Content-Type", "application/json")
        .timeout(HTTP_TIMEOUT)
        .body(jsjson::stringify(body, None))
        .send()
        .await
        .map_err(|e| format!("{url}: {e}"))?;
    let status = res.status().as_u16();
    let text = res.text().await.unwrap_or_default();
    Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
}

pub async fn ensure_session(state: &AppState, host: &str) -> Result<String, String> {
    let public_key = state.signer.get_public_key()?;
    let base = base_url(host);

    let stored = lock(state).get_session(host);
    if let Some(sid) = stored.as_str().filter(|s| !s.is_empty()) {
        let (status, res) = post_json(
            state,
            &format!("{base}/dSyncAuth/verify/session"),
            &json!({ "sessionId": sid, "publicKey": public_key }),
        )
        .await?;
        if status == 200 && res.get("error") == Some(&Value::Null) {
            return Ok(sid.to_string());
        }
    }

    let (status, challenge) = post_json(
        state,
        &format!("{base}/dSyncAuth/login"),
        &json!({ "publicKey": public_key }),
    )
    .await?;
    if status != 200 {
        return Err(format!("{host}: login challenge failed (HTTP {status})"));
    }
    let env = challenge
        .get("challenge")
        .and_then(|c| c.as_object())
        .ok_or_else(|| format!("{host}: no challenge in login response"))?;
    let solution = state.signer.decrypt(env, None)?;
    let (status, verified) = post_json(
        state,
        &format!("{base}/dSyncAuth/verify"),
        &json!({
            "identifier": challenge.get("identifier").cloned().unwrap_or(Value::Null),
            "solution": solution,
            "publicKey": public_key,
        }),
    )
    .await?;
    let sid = verified
        .get("sessionId")
        .and_then(|s| s.as_str())
        .unwrap_or_default()
        .to_string();
    if status != 200 || sid.is_empty() || verified.get("error") != Some(&Value::Null) {
        return Err(format!("{host}: challenge not accepted (HTTP {status})"));
    }
    lock(state).save_session(host, Value::String(sid.clone()))?;
    Ok(sid)
}

pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut tag = String::new();
    for c in html.chars() {
        match (in_tag, c) {
            (false, '<') => {
                in_tag = true;
                tag.clear();
            }
            (true, '>') => {
                in_tag = false;
                let t = tag.trim_start_matches('/').to_ascii_lowercase();
                if t.starts_with("br")
                    || t.starts_with('p')
                    || t.starts_with("div")
                    || t.starts_with("li")
                {
                    out.push(' ');
                }
            }
            (true, c) => tag.push(c),
            (false, c) => out.push(c),
        }
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate(s: &str, n: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= n {
        s.to_string()
    } else {
        chars[..n].iter().collect::<String>() + "..."
    }
}

fn str_of<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut cur = v;
    for p in path {
        cur = cur.get(*p)?;
    }
    cur.as_str()
}

fn id_of(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(jsjson::format_number(n)),
        _ => None,
    }
}

pub fn process_messenger_inbox(state: &AppState, inbox: &[Value]) -> Result<Vec<Notice>, String> {
    let public_key = state.signer.get_public_key()?;
    let own_gid = crypto::generate_gid(&public_key);
    let mut notices = Vec::new();

    for item in inbox {
        if item.get("type").and_then(|t| t.as_str()) != Some("messenger_user-message") {
            continue;
        }
        let message = match item.get("data") {
            Some(Value::Object(_)) => item["data"].clone(),
            Some(Value::String(s)) => match serde_json::from_str::<Value>(s) {
                Ok(v) => v,
                Err(_) => continue,
            },
            _ => continue,
        };
        if message.get("type").and_then(|t| t.as_str()) != Some("user_message") {
            continue;
        }
        let (Some(author_pk), Some(author_gid)) = (
            str_of(&message, &["author", "publicKey"]),
            str_of(&message, &["author", "gid"]),
        ) else {
            continue;
        };
        if crypto::generate_gid(author_pk) != author_gid {
            log::warn!("background: author gid does not match public key, message dropped");
            continue;
        }
        let Some(message_id) = id_of(message.get("messageId")) else {
            continue;
        };
        let home = str_of(&message, &["author", "home_server"]).map(|s| Value::String(s.into()));

        let mut store = lock(state);
        let mut chat = store.get_chat(author_gid)?;
        if chat.is_null() {
            let new_chat = json!({
                "publicKey": author_pk,
                "gid": author_gid,
                "title": format!("@{author_gid}"),
                "host": home.clone().unwrap_or(Value::Null),
                "home_server": home.unwrap_or(Value::Null),
                "lastMessage": null,
                "icon": null,
            });
            store.save_chat(author_gid, new_chat.clone())?;
            chat = new_chat;
        }
        let already_stored = !store.get_message(author_gid, &message_id)?.is_null();
        store.save_message(author_gid, &message_id, message.clone())?;
        drop(store);

        if already_stored || author_gid == own_gid {
            continue;
        }
        if crypto::verify_json(&message, Some(&Value::String(author_pk.into())))
            != Ok(Value::Bool(true))
        {
            log::warn!("background: message with invalid signature not notified");
            continue;
        }
        let text = match message.get(&own_gid).and_then(|e| match e {
            Value::Object(o) => Some(o.clone()),
            Value::String(s) => serde_json::from_str::<Map<String, Value>>(s).ok(),
            _ => None,
        }) {
            Some(env) => match state.signer.decrypt(&env, None) {
                Ok(Value::String(s)) => html_to_text(&s),
                Ok(other) => html_to_text(&jsjson::js_string(Some(&other))),
                Err(_) => String::new(),
            },
            None => String::new(),
        };
        let title = chat
            .get("title")
            .and_then(|t| t.as_str())
            .filter(|t| !t.is_empty())
            .map(|t| truncate(t, 25))
            .unwrap_or_else(|| "New Message!".into());
        notices.push(Notice { title, text });
    }
    Ok(notices)
}

pub async fn sync_messenger(state: &AppState) -> Result<Vec<Notice>, String> {
    let home = match lock(state).get_home_server() {
        Value::String(s) if !s.trim().is_empty() => s,
        _ => DEFAULT_HOME.to_string(),
    };
    let session = ensure_session(state, &home).await?;
    let public_key = state.signer.get_public_key()?;
    let since = lock(state).get_last_online();

    let mut sio = SioClient::connect(&base_url(&home), HTTP_TIMEOUT).await?;
    let res = sio
        .emit_with_ack(
            "/messenger/fetch",
            &json!({ "sessionId": session, "publicKey": public_key, "timestamp": since }),
            HTTP_TIMEOUT,
        )
        .await;
    sio.close().await;
    let res = res?;

    if let Some(err) = res.get("error").filter(|e| !e.is_null()) {
        lock(state).delete_session(&home)?;
        return Err(format!("{home}: {}", jsjson::js_string(Some(err))));
    }
    let inbox = res
        .get("inbox")
        .and_then(|i| i.as_array())
        .cloned()
        .unwrap_or_default();
    let notices = process_messenger_inbox(state, &inbox)?;
    lock(state).set_last_online(Value::from(crate::store::now_ms()))?;
    Ok(notices)
}

pub async fn fetch_server_inbox(
    state: &AppState,
    host: &str,
    session: Value,
) -> Result<Option<Value>, String> {
    let public_key = state.signer.get_public_key()?;
    let body = json!({ "publicKey": public_key, "sessionId": session });
    let base = base_url(host);
    let mut last_status = 0;
    for path in ["/messenger/fetch", "/inbox/fetch"] {
        let (status, json) = post_json(state, &format!("{base}{path}"), &body).await?;
        if status == 200 {
            return Ok(Some(json));
        }
        last_status = status;
        if status != 404 {
            break;
        }
    }
    log::info!("server inbox {host}: HTTP {last_status}");
    Ok(None)
}

pub async fn sync_server_inboxes(state: &AppState) -> Vec<Notice> {
    let servers: Vec<String> = match lock(state).get_servers() {
        Ok(Value::Object(o)) => o.keys().cloned().collect(),
        _ => vec![],
    };
    let mut notices = Vec::new();
    for host in servers {
        let session = match ensure_session(state, &host).await {
            Ok(s) => s,
            Err(e) => {
                log::info!("background: {e}");
                continue;
            }
        };
        let Ok(Some(res)) = fetch_server_inbox(state, &host, Value::String(session)).await else {
            continue;
        };
        let inbox = res
            .get("inbox")
            .and_then(|i| i.as_array())
            .cloned()
            .unwrap_or_default();
        for item in inbox {
            let mut message = item
                .get("data")
                .and_then(|d| d.get("message"))
                .filter(|m| m.is_object())
                .cloned()
                .unwrap_or_else(|| item.clone());
            let Some(message_id) = id_of(message.get("messageId")) else {
                continue;
            };
            if let Value::Object(m) = &mut message {
                m.insert(
                    "type".into(),
                    item.get("type").cloned().unwrap_or(Value::Null),
                );
                m.insert(
                    "inboxId".into(),
                    item.get("id").cloned().unwrap_or(Value::Null),
                );
                m.insert(
                    "isRead".into(),
                    item.get("isRead").cloned().unwrap_or(Value::Null),
                );
                m.insert("isServer".into(), Value::Bool(true));
                m.insert("host".into(), Value::String(host.clone()));
            }
            let mut store = lock(state);
            let known = match store.get_message(&host, &message_id) {
                Ok(v) => !v.is_null(),
                Err(e) => {
                    log::warn!("background: {e}");
                    continue;
                }
            };
            if let Err(e) = store.save_message(&host, &message_id, message.clone()) {
                log::warn!("background: {e}");
                continue;
            }
            drop(store);

            let unread = !jsjson::truthy(item.get("isRead"));
            if known || !unread || item.get("type").and_then(|t| t.as_str()) != Some("mention") {
                continue;
            }
            let author = str_of(&message, &["author", "name"]).unwrap_or("Someone");
            let channel = str_of(&message, &["channelName"]).unwrap_or("");
            notices.push(Notice {
                title: if channel.is_empty() {
                    format!("{author} mentioned you")
                } else {
                    format!("{author} mentioned you in #{channel}")
                },
                text: html_to_text(str_of(&message, &["message"]).unwrap_or("")),
            });
        }
    }
    notices
}

pub async fn sync_once(state: &AppState) -> Vec<Notice> {
    let mut notices = match sync_messenger(state).await {
        Ok(n) => n,
        Err(e) => {
            log::info!("background messenger sync: {e}");
            vec![]
        }
    };
    notices.extend(sync_server_inboxes(state).await);
    notices
}

#[cfg(mobile)]
pub fn start_loop(
    app: tauri::AppHandle,
    state: crate::bridge::SharedState,
    in_background: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    use std::sync::atomic::Ordering;
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(20)).await;
            if !in_background.load(Ordering::Relaxed) {
                continue;
            }
            log::info!("background sync round");
            let notices = sync_once(&state).await;
            log::info!("background sync: {} new notification(s)", notices.len());
            for n in notices {
                crate::notify::show_plain(&app, &n.title, &n.text);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::html_to_text;

    #[test]
    fn html_text() {
        assert_eq!(
            html_to_text("<p>Hallo <b>du</b></p><p>zweite&nbsp;Zeile &amp; mehr</p>"),
            "Hallo du zweite Zeile & mehr"
        );
        assert_eq!(html_to_text("a &lt;b&gt; c"), "a <b> c");
    }
}
