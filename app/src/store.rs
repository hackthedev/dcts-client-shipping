use crate::jsjson::{self, decode_uri_component, encode_uri_component, js_number, js_string};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Url;

type Result<T> = std::result::Result<T, String>;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn write_json(path: &Path, v: &Value, indent: &str) -> Result<()> {
    write_string_synced(path, &jsjson::stringify(v, Some(indent)))
}

fn write_string_synced(path: &Path, s: &str) -> Result<()> {
    use std::io::Write;
    let mut f = fs::File::create(path).map_err(|e| io_err(e, "open", path))?;
    f.write_all(s.as_bytes())
        .map_err(|e| io_err(e, "write", path))?;
    f.sync_all().map_err(|e| io_err(e, "fsync", path))?;
    Ok(())
}

fn io_err(e: std::io::Error, op: &str, path: &Path) -> String {
    format!("{e}, {op} '{}'", path.display())
}

fn list_names(path: &Path, keep: impl Fn(&fs::DirEntry) -> bool) -> Result<Vec<String>> {
    #[allow(unused_mut)]
    let mut names: Vec<String> = fs::read_dir(path)
        .map_err(|e| io_err(e, "scandir", path))?
        .filter_map(|e| e.ok())
        .filter(|e| keep(e))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    #[cfg(unix)]
    names.sort();
    Ok(names)
}

fn read_json(path: &Path) -> Result<Value> {
    let raw = fs::read_to_string(path).map_err(|e| io_err(e, "open", path))?;
    serde_json::from_str(&raw).map_err(|e| format!("{e} in JSON at '{}'", path.display()))
}

pub fn safe_component(what: &str, v: &str) -> Result<String> {
    let bad = v.is_empty()
        || v == "."
        || v == ".."
        || v.contains('/')
        || v.contains('\\')
        || v.contains('\0')
        || (cfg!(windows) && (v.contains(':') && v.len() >= 2 && v.as_bytes()[1] == b':'));
    if bad {
        return Err(format!("invalid {what}: {v:?}"));
    }
    Ok(v.to_string())
}

fn fav_gif_url(url: &str) -> Result<String> {
    let parsed = Url::parse(url).map_err(|e| format!("invalid gif url: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(format!("invalid gif url: {url:?}"));
    }
    Ok(parsed.to_string())
}

// any server can write these and every other server reads them, so only keep known fields
fn fav_gif_info(info: Option<&Value>) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(Value::Object(info)) = info else {
        return out;
    };
    for key in ["fileHash", "host", "name", "title", "tags", "query"] {
        if let Some(Value::String(s)) = info.get(key) {
            out.insert(key.into(), Value::String(s.clone()));
        }
    }
    for key in ["isSensitive", "isNSFW"] {
        if let Some(v) = info.get(key) {
            out.insert(key.into(), Value::Bool(jsjson::truthy(Some(v))));
        }
    }
    out
}

pub struct Store {
    pub app_data_dir: PathBuf,
    settings_path: PathBuf,
    pub settings: Map<String, Value>,
    baseline: Map<String, Value>,
    chat_cache: HashMap<String, Value>,
}

impl Store {
    pub fn init(app_data_dir: PathBuf) -> Result<Self> {
        let mut s = Store {
            settings_path: app_data_dir.join("settings.json"),
            app_data_dir,
            settings: Map::new(),
            baseline: Map::new(),
            chat_cache: HashMap::new(),
        };
        s.load()?;
        Ok(s)
    }

    fn ensure_defaults(&mut self) {
        for k in ["user", "client"] {
            let ok = matches!(self.settings.get(k), Some(v) if !v.is_null());
            if !ok {
                self.settings.insert(k.into(), Value::Object(Map::new()));
            }
        }
    }

    fn load(&mut self) -> Result<()> {
        self.settings = Map::new();
        if self.settings_path.exists() {
            let parsed = fs::read_to_string(&self.settings_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
            match parsed {
                Some(Value::Object(o)) => self.settings = o,
                _ => {
                    let corrupt =
                        PathBuf::from(format!("{}.corrupt", self.settings_path.display()));
                    let _ = fs::copy(&self.settings_path, corrupt);
                    let _ = fs::write(&self.settings_path, "{}");
                }
            }
        }
        self.ensure_defaults();
        self.baseline = self.settings.clone();

        if let Some(servers) = self.settings.get("servers").cloned() {
            self.migrate_servers(servers)?;
        }
        Ok(())
    }

    fn migrate_servers(&mut self, servers: Value) -> Result<()> {
        if let Value::Object(map) = servers {
            for (id, data) in map {
                let data = if data.is_null() {
                    Value::Object(Map::new())
                } else {
                    data
                };
                self.server_write(&id, "server.json", &data)?;
            }
        }
        self.settings.shift_remove("servers");
        self.save_settings()
    }

    pub fn save_settings(&mut self) -> Result<()> {
        let mut disk = Map::new();
        if self.settings_path.exists() {
            match read_json(&self.settings_path) {
                Ok(Value::Object(o)) => disk = o,
                _ => return Err("settings.json is unreadable, not overwriting it".into()),
            }
        }

        let mut keys: Vec<String> = self.settings.keys().cloned().collect();
        for k in self.baseline.keys() {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
        for key in keys {
            if self.settings.get(&key) == self.baseline.get(&key) {
                continue;
            }
            match self.settings.get(&key) {
                None => {
                    disk.shift_remove(&key);
                }
                Some(v) => {
                    disk.insert(key.clone(), v.clone());
                }
            }
        }

        if let Some(dir) = self.settings_path.parent() {
            fs::create_dir_all(dir).map_err(|e| io_err(e, "mkdir", dir))?;
        }
        write_json(&self.settings_path, &Value::Object(disk.clone()), "  ")?;

        self.settings.retain(|k, _| disk.contains_key(k));
        for (k, v) in disk {
            if self.settings.get(&k) != Some(&v) {
                self.settings.insert(k, v);
            }
        }
        self.ensure_defaults();
        self.baseline = self.settings.clone();
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Option<&Value> {
        self.settings.get(key).filter(|v| !v.is_null())
    }

    pub fn save_setting(&mut self, key: &str, value: Value) -> Result<()> {
        self.settings.insert(key.into(), value);
        self.save_settings()
    }

    fn user_mut(&mut self) -> &mut Map<String, Value> {
        if !self
            .settings
            .get("user")
            .map(|v| v.is_object())
            .unwrap_or(false)
        {
            self.settings
                .insert("user".into(), Value::Object(Map::new()));
        }
        self.settings
            .get_mut("user")
            .unwrap()
            .as_object_mut()
            .unwrap()
    }

    fn client_mut(&mut self) -> &mut Map<String, Value> {
        if !self
            .settings
            .get("client")
            .map(|v| v.is_object())
            .unwrap_or(false)
        {
            self.settings
                .insert("client".into(), Value::Object(Map::new()));
        }
        self.settings
            .get_mut("client")
            .unwrap()
            .as_object_mut()
            .unwrap()
    }

    pub fn user_get(&self, key: &str) -> Value {
        self.settings
            .get("user")
            .and_then(|u| u.get(key))
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or(Value::Null)
    }

    pub fn user_set(&mut self, key: &str, v: Value) -> Result<()> {
        self.user_mut().insert(key.into(), v);
        self.save_settings()
    }

    pub fn get_last_online(&self) -> Value {
        self.settings
            .get("client")
            .and_then(|c| c.get("lastOnline"))
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or(Value::from(0))
    }

    pub fn set_last_online(&mut self, ts: Value) -> Result<()> {
        self.client_mut().insert("lastOnline".into(), ts);
        self.save_settings()
    }

    fn touch_last_online(&mut self) -> Result<()> {
        self.client_mut()
            .insert("lastOnline".into(), Value::from(now_ms()));
        self.save_settings()
    }

    pub fn save_session(&mut self, id: &str, session: Value) -> Result<()> {
        if id.is_empty() {
            return Err("id is required".into());
        }
        if !self
            .settings
            .get("sessions")
            .map(|v| v.is_object())
            .unwrap_or(false)
        {
            self.settings
                .insert("sessions".into(), Value::Object(Map::new()));
        }
        let sessions = self
            .settings
            .get_mut("sessions")
            .unwrap()
            .as_object_mut()
            .unwrap();
        sessions.insert(id.into(), session);
        self.save_settings()
    }

    pub fn get_session(&self, id: &str) -> Value {
        if id.is_empty() {
            return Value::Null;
        }
        self.settings
            .get("sessions")
            .and_then(|s| s.get(id))
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or(Value::Null)
    }

    pub fn delete_session(&mut self, id: &str) -> Result<()> {
        let Some(Value::Object(sessions)) = self.settings.get_mut("sessions") else {
            return Ok(());
        };
        sessions.shift_remove(id);
        self.save_settings()
    }

    fn chats_root(&self) -> PathBuf {
        self.app_data_dir.join("chats")
    }

    fn chat_dir(&self, chat_id: &str) -> Result<PathBuf> {
        Ok(self.chats_root().join(safe_component("chatId", chat_id)?))
    }

    pub fn save_chat(&mut self, chat_id: &str, data: Value) -> Result<()> {
        if chat_id.is_empty() {
            return Err("chatId is required".into());
        }
        let empty = match &data {
            Value::Object(o) => o.is_empty(),
            Value::Array(a) => a.is_empty(),
            Value::String(s) => s.is_empty(),
            _ => true,
        };
        if empty {
            return Err("data was empty".into());
        }
        let dir = self.chat_dir(chat_id)?;
        let messages = dir.join("messages");
        fs::create_dir_all(&messages).map_err(|e| io_err(e, "mkdir", &messages))?;

        self.chat_cache.insert(chat_id.into(), data.clone());
        write_json(&dir.join("config.json"), &data, "    ")?;
        self.touch_last_online()
    }

    pub fn get_chat(&self, chat_id: &str) -> Result<Value> {
        if chat_id.is_empty() {
            return Ok(Value::Null);
        }
        let cfg = self.chat_dir(chat_id)?.join("config.json");
        if !cfg.exists() {
            return Ok(Value::Null);
        }
        if let Some(c) = self.chat_cache.get(chat_id) {
            return Ok(c.clone());
        }
        read_json(&cfg)
    }

    pub fn get_chats(&mut self) -> Result<Value> {
        let root = self.chats_root();
        fs::create_dir_all(&root).map_err(|e| io_err(e, "mkdir", &root))?;
        let ids = list_names(&root, |_| true)?;

        let mut chats = Map::new();
        for id in ids {
            let folder = root.join(&id);
            let cfg = folder.join("config.json");
            if !cfg.exists() {
                self.chat_cache.remove(&id);
                if folder.is_dir() {
                    let _ = fs::remove_dir_all(&folder);
                } else {
                    let _ = fs::remove_file(&folder);
                }
                continue;
            }
            if let Some(c) = self.chat_cache.get(&id) {
                chats.insert(id, c.clone());
                continue;
            }
            match read_json(&cfg) {
                Ok(v) => {
                    chats.insert(id, v);
                }
                Err(e) => log::warn!("skipping unreadable chat {id}: {e}"),
            }
        }
        Ok(Value::Object(chats))
    }

    pub fn save_message(&mut self, chat_id: &str, message_id: &str, data: Value) -> Result<()> {
        if chat_id.is_empty() {
            return Err("chatId is required".into());
        }
        if message_id.is_empty() {
            return Err("messageId is required".into());
        }
        let dir = self.chat_dir(chat_id)?;
        let file_name = safe_component("messageId", &format!("{message_id}.json"))?;
        safe_component("messageId", message_id)?;

        if !dir.join("config.json").exists() {
            let mut o = Map::new();
            o.insert("id".into(), Value::String(chat_id.into()));
            self.save_chat(chat_id, Value::Object(o))?;
        }
        let messages = dir.join("messages");
        fs::create_dir_all(&messages).map_err(|e| io_err(e, "mkdir", &messages))?;
        write_json(&messages.join(file_name), &data, "    ")?;
        self.touch_last_online()
    }

    pub fn get_message(&self, chat_id: &str, message_id: &str) -> Result<Value> {
        if chat_id.is_empty() || message_id.is_empty() {
            return Ok(Value::Null);
        }
        let dir = self.chat_dir(chat_id)?.join("messages");
        let name = if message_id.ends_with(".json") {
            message_id.to_string()
        } else {
            format!("{message_id}.json")
        };
        let p = dir.join(safe_component("messageId", &name)?);
        if !p.exists() {
            return Ok(Value::Null);
        }
        read_json(&p)
    }

    pub fn get_messages(
        &self,
        chat_id: &str,
        timestamp: Option<&Value>,
        desc: Option<&Value>,
    ) -> Result<Value> {
        if chat_id.is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        let limit = 50;
        let chat = self.chat_dir(chat_id)?;
        let messages_path = chat.join("messages");
        if !chat.join("config.json").exists() || !messages_path.exists() {
            return Ok(Value::Object(Map::new()));
        }

        let ts = match timestamp {
            None => now_ms() as f64,
            Some(v) => js_number(Some(v)),
        };
        let desc = match desc {
            None => true,
            Some(v) => jsjson::truthy(Some(v)),
        };

        let names = list_names(&messages_path, |e| e.path().is_file())?;

        let mut list: Vec<(String, f64, Value)> = Vec::new();
        for name in names {
            let data = match read_json(&messages_path.join(&name)) {
                Ok(v) => v,
                Err(e) => {
                    log::warn!("skipping unreadable message {name}: {e}");
                    continue;
                }
            };
            let created = match data.get("timestamp") {
                None | Some(Value::Null) => 0.0,
                Some(v) => js_number(Some(v)),
            };
            if desc && created >= ts {
                continue;
            }
            if !desc && created <= ts {
                continue;
            }
            list.push((name, created, data));
        }

        list.sort_by(|a, b| {
            let (x, y) = if desc { (b.1, a.1) } else { (a.1, b.1) };
            x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal)
        });
        list.truncate(limit);

        let mut out = Map::new();
        for (name, _, data) in list {
            out.insert(name, data);
        }
        Ok(Value::Object(out))
    }

    pub fn get_chat_last_message(&self, chat_id: &str) -> Result<Value> {
        if chat_id.is_empty() {
            return Ok(Value::Null);
        }
        let msgs = self.get_messages(
            chat_id,
            Some(&Value::from(now_ms())),
            Some(&Value::Bool(true)),
        )?;
        let mut list: Vec<Value> = match msgs {
            Value::Object(o) => o.into_iter().map(|(_, v)| v).collect(),
            _ => vec![],
        };
        if list.is_empty() {
            return Ok(Value::Null);
        }
        let ts = |v: &Value| match v.get("timestamp") {
            None | Some(Value::Null) => 0.0,
            Some(t) => js_number(Some(t)),
        };
        list.sort_by(|a, b| {
            ts(b)
                .partial_cmp(&ts(a))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        Ok(list.into_iter().next().unwrap_or(Value::Null))
    }

    pub fn delete_chat(&mut self, chat_id: &str) -> Result<bool> {
        if chat_id.is_empty() {
            return Ok(false);
        }
        let dir = self.chat_dir(chat_id)?;
        self.chat_cache.remove(chat_id);
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|e| io_err(e, "rm", &dir))?;
        }
        Ok(!dir.exists())
    }

    pub fn get_chats_unread(&mut self) -> Result<Value> {
        let chats = self.get_chats()?;
        let mut out = Map::new();
        if let Value::Object(chats) = chats {
            for (id, chat) in chats {
                let last = self.get_chat_last_message(&id)?;
                if last.is_null() {
                    continue;
                }
                let last_read = match chat.get("lastRead") {
                    None | Some(Value::Null) => 0.0,
                    Some(v) => js_number(Some(v)),
                };
                let last_ts = match last.get("timestamp").filter(|v| !v.is_null()) {
                    Some(v) => js_number(Some(v)),
                    None => match last.get("createdAt").filter(|v| !v.is_null()) {
                        Some(v) => js_number(Some(v)),
                        None => 0.0,
                    },
                };
                if last_ts > last_read {
                    let mut entry = match chat {
                        Value::Object(o) => o,
                        _ => Map::new(),
                    };
                    entry.insert("lastMessage".into(), last);
                    out.insert(id, Value::Object(entry));
                }
            }
        }
        Ok(Value::Object(out))
    }

    fn servers_root(&self) -> PathBuf {
        self.app_data_dir.join("servers")
    }

    fn server_dir(&self, id: &str) -> Result<PathBuf> {
        let enc = encode_uri_component(id);
        if enc.is_empty() || enc == "." || enc == ".." {
            return Err(format!("invalid server id: {id:?}"));
        }
        Ok(self.servers_root().join(enc))
    }

    fn server_read(&self, id: &str, file: &str) -> Value {
        match self.server_dir(id) {
            Ok(d) => read_json(&d.join("config").join(file)).unwrap_or(Value::Null),
            Err(_) => Value::Null,
        }
    }

    fn server_write(&self, id: &str, file: &str, data: &Value) -> Result<()> {
        let dir = self.server_dir(id)?.join("config");
        fs::create_dir_all(&dir).map_err(|e| io_err(e, "mkdir", &dir))?;
        write_json(&dir.join(file), data, "    ")
    }

    pub fn save_server(
        &mut self,
        id: &str,
        data: Option<&Value>,
        is_fav: Option<bool>,
    ) -> Result<()> {
        if id.is_empty() {
            return Err("id is required".into());
        }
        let mut server = match self.server_read(id, "server.json") {
            Value::Object(o) => o,
            _ => Map::new(),
        };
        match data {
            Some(Value::Object(o)) => {
                for (k, v) in o {
                    server.insert(k.clone(), v.clone());
                }
            }
            Some(Value::Array(a)) => {
                for (i, v) in a.iter().enumerate() {
                    server.insert(i.to_string(), v.clone());
                }
            }
            _ => {}
        }
        if let Some(f) = is_fav {
            server.insert("fav".into(), Value::Bool(f));
        }
        self.server_write(id, "server.json", &Value::Object(server))
    }

    pub fn set_home_server(&mut self, address: Value) -> Result<()> {
        self.settings.insert("homeServer".into(), address);
        self.save_settings()
    }

    pub fn get_home_server(&self) -> Value {
        self.get_setting("homeServer")
            .cloned()
            .unwrap_or(Value::Null)
    }

    pub fn get_server(&self, id: &str) -> Value {
        if id.is_empty() {
            return Value::Null;
        }
        self.server_read(id, "server.json")
    }

    pub fn get_servers(&self) -> Result<Value> {
        let root = self.servers_root();
        let mut out = Map::new();
        if !root.exists() {
            out.insert("chat.dcts.community".into(), Value::Object(Map::new()));
            return Ok(Value::Object(out));
        }
        let names = list_names(&root, |e| {
            e.file_type().map(|t| t.is_dir()).unwrap_or(false)
        })?;
        for name in names {
            let Some(id) = decode_uri_component(&name) else {
                log::warn!("skipping server folder with invalid name {name:?}");
                continue;
            };
            let data = match self.server_read(&id, "server.json") {
                Value::Null => Value::Object(Map::new()),
                v => v,
            };
            out.insert(id, data);
        }
        Ok(Value::Object(out))
    }

    pub fn delete_server(&mut self, id: &str) -> Result<()> {
        if id.is_empty() {
            return Ok(());
        }
        let dir = self.server_dir(id)?;
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|e| io_err(e, "rm", &dir))?;
        }
        if self.settings.get("homeServer").and_then(|v| v.as_str()) == Some(id) {
            self.settings.shift_remove("homeServer");
            self.save_settings()?;
        }
        Ok(())
    }

    fn fav_gifs_path(&self) -> PathBuf {
        self.app_data_dir.join("favgifs.json")
    }

    pub fn get_fav_gifs(&self) -> Result<Vec<Value>> {
        let path = self.fav_gifs_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        // the web client removes gifs that are missing here, so never pretend the list is empty
        match read_json(&path)? {
            Value::Array(gifs) => Ok(gifs),
            _ => Err("favgifs.json is unreadable, not overwriting it".into()),
        }
    }

    fn write_fav_gifs(&self, gifs: Vec<Value>) -> Result<()> {
        let path = self.fav_gifs_path();
        let tmp = path.with_extension("json.tmp");
        write_json(&tmp, &Value::Array(gifs), "  ")?;
        fs::rename(&tmp, &path).map_err(|e| io_err(e, "rename", &path))
    }

    pub fn save_fav_gif(&mut self, url: &str, info: Option<&Value>) -> Result<()> {
        let url = fav_gif_url(url)?;
        let mut gifs = self.get_fav_gifs()?;
        let index = match gifs.iter().position(|g| g["url"] == url.as_str()) {
            Some(i) => i,
            None => {
                let mut gif = Map::new();
                gif.insert("url".into(), Value::String(url));
                gifs.push(Value::Object(gif));
                gifs.len() - 1
            }
        };
        if let Some(gif) = gifs[index].as_object_mut() {
            gif.extend(fav_gif_info(info));
        }
        self.write_fav_gifs(gifs)
    }

    pub fn delete_fav_gif(&mut self, url: &str) -> Result<()> {
        let url = fav_gif_url(url)?;
        let mut gifs = self.get_fav_gifs()?;
        let count = gifs.len();
        gifs.retain(|g| g["url"] != url.as_str());
        if gifs.len() == count {
            return Ok(());
        }
        self.write_fav_gifs(gifs)
    }
}

pub fn id_string(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(other) => Some(js_string(Some(other))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store() -> (tempfile::TempDir, Store) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::init(d.path().to_path_buf()).unwrap();
        (d, s)
    }

    #[test]
    fn traversal_is_rejected() {
        let (d, mut s) = store();
        fs::write(d.path().join("privatekey.json"), "x").unwrap();
        assert!(s.delete_chat("..").is_err());
        assert!(s.delete_chat("../..").is_err());
        assert!(s.delete_server("..").is_err());
        assert!(s.save_message("abc", "../../evil", json!({"a":1})).is_err());
        assert!(d.path().join("privatekey.json").exists());
    }

    #[test]
    fn chats_and_messages() {
        let (_d, mut s) = store();
        s.save_chat("gid1", json!({"gid":"gid1","lastRead":0}))
            .unwrap();
        for i in 1..=60u64 {
            s.save_message(
                "gid1",
                &i.to_string(),
                json!({"timestamp": i, "messageId": i}),
            )
            .unwrap();
        }
        let m = s.get_messages("gid1", None, None).unwrap();
        let keys: Vec<_> = m.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys.len(), 50);
        assert_eq!(keys[0], "60.json");
        let m = s
            .get_messages("gid1", Some(&json!(10)), Some(&json!(false)))
            .unwrap();
        assert_eq!(m.as_object().unwrap().keys().next().unwrap(), "11.json");
        let last = s.get_chat_last_message("gid1").unwrap();
        assert_eq!(last["timestamp"], json!(60));
        let unread = s.get_chats_unread().unwrap();
        assert!(unread.get("gid1").is_some());
        assert_eq!(s.get_message("gid1", "5").unwrap()["timestamp"], json!(5));
        assert!(s.delete_chat("gid1").unwrap());
        assert_eq!(s.get_chat("gid1").unwrap(), Value::Null);
    }

    #[test]
    fn settings_merge_with_disk() {
        let (d, mut s) = store();
        s.user_set("alias", json!("bob")).unwrap();
        let p = d.path().join("settings.json");
        let mut disk: Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
        disk["window.bounds"] = json!({"x": 1});
        fs::write(&p, serde_json::to_string(&disk).unwrap()).unwrap();
        s.set_last_online(json!(5)).unwrap();
        let disk: Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(disk["window.bounds"]["x"], json!(1));
        assert_eq!(disk["client"]["lastOnline"], json!(5));
        assert_eq!(disk["user"]["alias"], json!("bob"));
    }

    #[test]
    fn servers() {
        let (_d, mut s) = store();
        assert!(s
            .get_servers()
            .unwrap()
            .get("chat.dcts.community")
            .is_some());
        s.save_server("localhost:2052", Some(&json!({"name":"x"})), None)
            .unwrap();
        s.save_server("localhost:2052", Some(&json!(false)), None)
            .unwrap();
        assert_eq!(s.get_server("localhost:2052")["name"], json!("x"));
        s.set_home_server(json!("localhost:2052")).unwrap();
        s.delete_server("localhost:2052").unwrap();
        assert_eq!(s.get_home_server(), Value::Null);
    }

    #[test]
    fn fav_gifs() {
        let (d, mut s) = store();
        assert!(s.get_fav_gifs().unwrap().is_empty());

        s.save_fav_gif("https://a.b/1.gif", None).unwrap();
        s.save_fav_gif(
            "https://a.b/2.gif",
            Some(
                &json!({"url": "https://evil/", "isNSFW": 1, "host": null, "tags": "cat", "x": {}}),
            ),
        )
        .unwrap();
        // storing it again doesn't duplicate it or drop the known info
        s.save_fav_gif("https://a.b/2.gif", None).unwrap();

        let s2 = Store::init(d.path().to_path_buf()).unwrap();
        assert_eq!(
            s2.get_fav_gifs().unwrap(),
            vec![
                json!({"url": "https://a.b/1.gif"}),
                json!({"url": "https://a.b/2.gif", "tags": "cat", "isNSFW": true}),
            ]
        );

        s.delete_fav_gif("https://a.b/1.gif").unwrap();
        s.delete_fav_gif("https://a.b/missing.gif").unwrap();
        assert_eq!(s.get_fav_gifs().unwrap().len(), 1);
    }

    #[test]
    fn invalid_fav_gif_urls_are_rejected() {
        let (_d, mut s) = store();
        for url in [
            "",
            "1.gif",
            "javascript:alert(1)",
            "file:///c:/1.gif",
            "https://u:p@a.b/1.gif",
        ] {
            assert!(s.save_fav_gif(url, None).is_err(), "{url}");
        }
        assert!(s.get_fav_gifs().unwrap().is_empty());
    }

    #[test]
    fn unreadable_fav_gifs_are_kept() {
        let (d, mut s) = store();
        let path = d.path().join("favgifs.json");
        for broken in ["[{", "{}"] {
            fs::write(&path, broken).unwrap();
            assert!(s.get_fav_gifs().is_err());
            assert!(s.save_fav_gif("https://a.b/1.gif", None).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        }
    }

    #[test]
    fn migrates_old_servers() {
        let d = tempfile::tempdir().unwrap();
        fs::write(
            d.path().join("settings.json"),
            r#"{"servers":{"a.b":{"name":"n"}},"user":{"alias":"z"}}"#,
        )
        .unwrap();
        let s = Store::init(d.path().to_path_buf()).unwrap();
        assert_eq!(s.get_server("a.b")["name"], json!("n"));
        let disk = fs::read_to_string(d.path().join("settings.json")).unwrap();
        assert!(!disk.contains("servers"));
        assert!(disk.contains("\"alias\": \"z\""));
    }

    #[test]
    fn corrupt_settings_recovered() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("settings.json"), "null").unwrap();
        let s = Store::init(d.path().to_path_buf()).unwrap();
        assert!(s.settings.get("user").unwrap().is_object());
        assert!(d.path().join("settings.json.corrupt").exists());
    }
}
