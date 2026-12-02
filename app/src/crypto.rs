use crate::jsjson::{self, js_len, js_substring};
use aes_gcm::aead::consts::{U12, U16};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::aes::Aes256;
use aes_gcm::AesGcm;
use base64::Engine;
use rand::RngCore;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs1::DecodeRsaPublicKey;
use rsa::pkcs8::{
    DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey, LineEnding,
};
use rsa::{Oaep, Pkcs1v15Sign, RsaPrivateKey, RsaPublicKey};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

pub const SIG_FIELD: &str = "sig";

type Result<T> = std::result::Result<T, String>;

pub fn b64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

pub fn b64_decode_lenient(s: &str) -> Vec<u8> {
    let mut clean = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '+' | '/' => clean.push(c),
            '-' => clean.push('+'),
            '_' => clean.push('/'),
            '=' => break,
            _ => {}
        }
    }
    if clean.len() % 4 == 1 {
        clean.pop();
    }
    base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(clean.as_bytes())
        .unwrap_or_default()
}

pub fn normalize_public_key(key: &str) -> String {
    let mut k = key.to_string();
    k = replace_ci_br(&k, true);
    k = replace_ci_br(&k, false);
    k = k.replace("\r\n", "\n").replace('\r', "\n");
    let k = k.trim_matches(is_js_whitespace).to_string();

    if !(k.contains("BEGIN PUBLIC KEY") || k.contains("BEGIN RSA PUBLIC KEY")) {
        return k;
    }

    let mut collapsed = String::with_capacity(k.len());
    let mut last_nl = false;
    for c in k.chars() {
        if c == '\n' {
            if !last_nl {
                collapsed.push('\n');
            }
            last_nl = true;
        } else {
            collapsed.push(c);
            last_nl = false;
        }
    }
    let mut k = collapsed;
    k = replace_marker_ws(&k, "-----BEGIN PUBLIC KEY-----");
    k = k.replace("-----END PUBLIC KEY-----", "\n-----END PUBLIC KEY-----");
    k = replace_marker_ws(&k, "-----BEGIN RSA PUBLIC KEY-----");
    k = k.replace(
        "-----END RSA PUBLIC KEY-----",
        "\n-----END RSA PUBLIC KEY-----",
    );

    let is_rsa = k.contains("BEGIN RSA PUBLIC KEY");
    let (begin, end) = if is_rsa {
        (
            "-----BEGIN RSA PUBLIC KEY-----",
            "-----END RSA PUBLIC KEY-----",
        )
    } else {
        ("-----BEGIN PUBLIC KEY-----", "-----END PUBLIC KEY-----")
    };
    let body = k.replacen(begin, "", 1).replacen(end, "", 1);
    let body: String = body.chars().filter(|c| !is_js_whitespace(*c)).collect();
    let units: Vec<char> = body.chars().collect();
    let body = if units.is_empty() {
        body
    } else {
        units
            .chunks(64)
            .map(|c| c.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!("{begin}\n{body}\n{end}")
}

fn is_js_whitespace(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn replace_ci_br(s: &str, escaped: bool) -> String {
    let (open, close) = if escaped {
        ("&lt;br", "&gt;")
    } else {
        ("<br", ">")
    };
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let bytes = s.as_bytes();
    while i < s.len() {
        if lower[i..].starts_with(open) {
            let mut j = i + open.len();
            while j < s.len() {
                let c = s[j..].chars().next().unwrap();
                if c.is_whitespace() {
                    j += c.len_utf8();
                } else {
                    break;
                }
            }
            if j < s.len() && bytes[j] == b'/' {
                j += 1;
            }
            if lower[j..].starts_with(close) {
                out.push('\n');
                i = j + close.len();
                continue;
            }
        }
        let c = s[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out
}

fn replace_marker_ws(s: &str, marker: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find(marker) {
        out.push_str(&rest[..pos]);
        out.push_str(marker);
        out.push('\n');
        rest = rest[pos + marker.len()..].trim_start_matches(is_js_whitespace);
    }
    out.push_str(rest);
    out
}

pub fn generate_gid(public_key: &str) -> String {
    let part = if js_len(public_key) >= 120 {
        js_substring(public_key, 80, 120)
    } else {
        public_key.to_string()
    };
    b64(part.as_bytes())
}

fn parse_public_key(pem: &str) -> Result<RsaPublicKey> {
    RsaPublicKey::from_public_key_pem(pem)
        .or_else(|_| RsaPublicKey::from_pkcs1_pem(pem))
        .map_err(|e| format!("error:1E08010C:DECODER routines::unsupported ({e})"))
}

fn parse_private_key(pem: &str) -> Result<RsaPrivateKey> {
    RsaPrivateKey::from_pkcs8_pem(pem)
        .or_else(|_| RsaPrivateKey::from_pkcs1_pem(pem))
        .map_err(|e| format!("invalid private key ({e})"))
}

pub fn sign_bytes(key: &RsaPrivateKey, data: &[u8]) -> Result<String> {
    let digest = Sha256::digest(data);
    key.sign(Pkcs1v15Sign::new::<Sha256>(), &digest)
        .map(|s| b64(&s))
        .map_err(|e| e.to_string())
}

pub fn verify_bytes(data: &[u8], signature_b64: &str, public_key: &str) -> bool {
    let pem = normalize_public_key(public_key);
    let Ok(key) = parse_public_key(&pem) else {
        return false;
    };
    let sig = b64_decode_lenient(signature_b64);
    let digest = Sha256::digest(data);
    key.verify(Pkcs1v15Sign::new::<Sha256>(), &digest, &sig)
        .is_ok()
}

pub fn plaintext_of(data: &Value) -> String {
    match data {
        Value::String(s) => s.clone(),
        other => jsjson::stable_stringify(other),
    }
}

fn pbkdf2_key(password: &str, salt: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, 100_000, &mut key);
    key
}

fn gcm_encrypt(key: &[u8; 32], iv: &[u8; 12], plaintext: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    let cipher = AesGcm::<Aes256, U12>::new(key.into());
    let mut out = cipher
        .encrypt(
            iv.into(),
            Payload {
                msg: plaintext,
                aad: &[],
            },
        )
        .map_err(|_| "encryption failed".to_string())?;
    let tag = out.split_off(out.len() - 16);
    Ok((out, tag))
}

fn gcm_decrypt(key: &[u8], iv: &[u8], tag: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>> {
    if key.len() != 32 {
        return Err("Invalid key length".into());
    }
    if tag.len() != 16 {
        return Err("Invalid authentication tag length: ".to_string() + &tag.len().to_string());
    }
    let mut buf = ciphertext.to_vec();
    buf.extend_from_slice(tag);
    let fail = |_| "Unsupported state or unable to authenticate data".to_string();
    match iv.len() {
        12 => AesGcm::<Aes256, U12>::new(key.into())
            .decrypt(iv.into(), buf.as_slice())
            .map_err(fail),
        16 => AesGcm::<Aes256, U16>::new(key.into())
            .decrypt(iv.into(), buf.as_slice())
            .map_err(fail),
        _ => Err("Invalid initialization vector".into()),
    }
}

pub fn encrypt(data: &Value, recipient: &str) -> Result<Value> {
    let plaintext = plaintext_of(data);
    let recipient = normalize_public_key(recipient);
    let mut rng = rand::thread_rng();

    let mut env = Map::new();
    let aes_key: [u8; 32];
    if recipient.contains("BEGIN PUBLIC KEY") || recipient.contains("BEGIN RSA PUBLIC KEY") {
        let pubkey = parse_public_key(&recipient)?;
        let mut k = [0u8; 32];
        rng.fill_bytes(&mut k);
        let enc = pubkey
            .encrypt(&mut rng, Oaep::new::<sha1::Sha1>(), &k)
            .map_err(|e| e.to_string())?;
        aes_key = k;
        env.insert("method".into(), "rsa".into());
        env.insert("encKey".into(), b64(&enc).into());
    } else {
        let mut salt = [0u8; 16];
        rng.fill_bytes(&mut salt);
        aes_key = pbkdf2_key(&recipient, &salt);
        env.insert("method".into(), "password".into());
        env.insert("salt".into(), b64(&salt).into());
    }

    let mut iv = [0u8; 12];
    rng.fill_bytes(&mut iv);
    let (ct, tag) = gcm_encrypt(&aes_key, &iv, plaintext.as_bytes())?;
    env.insert("iv".into(), b64(&iv).into());
    env.insert("tag".into(), b64(&tag).into());
    env.insert("ciphertext".into(), b64(&ct).into());
    Ok(Value::Object(env))
}

fn env_str<'a>(env: &'a Map<String, Value>, key: &str) -> Result<&'a str> {
    match env.get(key) {
        Some(Value::String(s)) => Ok(s),
        _ => Err(format!(
            "The first argument must be of type string or an instance of Buffer, ArrayBuffer, or Array or an Array-like Object. Received {}",
            match env.get(key) {
                None => "undefined".into(),
                Some(v) => jsjson::js_string(Some(v)),
            }
        )),
    }
}

fn parse_or_text(bytes: Vec<u8>) -> Value {
    let txt = String::from_utf8_lossy(&bytes).into_owned();
    serde_json::from_str::<Value>(&txt).unwrap_or(Value::String(txt))
}

pub struct Signer {
    key_file: PathBuf,
    state: Mutex<Option<CachedKey>>,
}

struct CachedKey {
    stamp: Option<(SystemTime, u64)>,
    private_pem: String,
    public_pem: String,
    key: RsaPrivateKey,
}

fn file_stamp(p: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

impl Signer {
    pub fn new(key_file: PathBuf) -> Self {
        Self {
            key_file,
            state: Mutex::new(None),
        }
    }

    fn load_from_disk(&self) -> std::result::Result<CachedKey, LoadError> {
        let raw = match std::fs::read_to_string(&self.key_file) {
            Ok(r) => r,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(LoadError::Missing),
            Err(e) => return Err(LoadError::Invalid(e.to_string())),
        };
        let stamp = file_stamp(&self.key_file);
        let parsed: Value =
            serde_json::from_str(&raw).map_err(|e| LoadError::Invalid(e.to_string()))?;
        let private_pem = parsed
            .get("privateKey")
            .and_then(|v| v.as_str())
            .ok_or_else(|| LoadError::Invalid("privateKey missing".into()))?
            .to_string();
        let key = parse_private_key(&private_pem).map_err(LoadError::Invalid)?;
        let public_pem = RsaPublicKey::from(&key)
            .to_public_key_pem(LineEnding::LF)
            .map_err(|e| LoadError::Invalid(e.to_string()))?;
        Ok(CachedKey {
            stamp,
            private_pem,
            public_pem,
            key,
        })
    }

    fn generate(&self) -> Result<CachedKey> {
        let mut rng = rand::thread_rng();
        let key = RsaPrivateKey::new(&mut rng, 2048).map_err(|e| e.to_string())?;
        let private_pem = key
            .to_pkcs8_pem(LineEnding::LF)
            .map_err(|e| e.to_string())?
            .to_string();
        let public_pem = RsaPublicKey::from(&key)
            .to_public_key_pem(LineEnding::LF)
            .map_err(|e| e.to_string())?;

        let mut obj = Map::new();
        obj.insert("privateKey".into(), Value::String(private_pem.clone()));
        let json = jsjson::stringify(&Value::Object(obj), Some("  "));
        if let Some(dir) = self.key_file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        write_private(&self.key_file, json.as_bytes()).map_err(|e| e.to_string())?;
        Ok(CachedKey {
            stamp: file_stamp(&self.key_file),
            private_pem,
            public_pem,
            key,
        })
    }

    fn with_key<T>(&self, f: impl FnOnce(&CachedKey) -> T) -> Result<T> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "signer lock poisoned".to_string())?;
        let current = file_stamp(&self.key_file);
        let fresh = matches!(&*guard, Some(c) if c.stamp.is_some() && c.stamp == current);
        if !fresh {
            let loaded = match self.load_from_disk() {
                Ok(k) => k,
                Err(LoadError::Missing) => self.generate()?,
                Err(LoadError::Invalid(why)) => {
                    let ts = SystemTime::now()
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0);
                    let backup = self.key_file.with_extension(format!("json.invalid-{ts}"));
                    let _ = std::fs::copy(&self.key_file, &backup);
                    log::warn!(
                        "private key file invalid ({why}), backed up to {}",
                        backup.display()
                    );
                    self.generate()?
                }
            };
            *guard = Some(loaded);
        }
        Ok(f(guard.as_ref().unwrap()))
    }

    pub fn get_private_key(&self) -> Result<String> {
        self.with_key(|k| k.private_pem.clone())
    }

    pub fn get_public_key(&self) -> Result<String> {
        self.with_key(|k| k.public_pem.clone())
    }

    pub fn sign_string(&self, text: &str) -> Result<String> {
        self.with_key(|k| sign_bytes(&k.key, text.as_bytes()))?
    }

    pub fn sign_data(&self, data: &Value) -> Result<String> {
        self.sign_string(&plaintext_of(data))
    }

    pub fn decrypt(&self, env: &Map<String, Value>, password: Option<&str>) -> Result<Value> {
        let method = env.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let aes_key: Vec<u8> = match method {
            "rsa" => {
                let enc = b64_decode_lenient(env_str(env, "encKey")?);
                self.with_key(|k| k.key.decrypt(Oaep::new::<sha1::Sha1>(), &enc))?
                    .map_err(|_| "error:02000079:rsa routines::oaep decoding error".to_string())?
            }
            "password" => {
                let pw = password
                    .filter(|p| !p.is_empty())
                    .ok_or_else(|| "Password required for password-based decryption".to_string())?;
                let salt = b64_decode_lenient(env_str(env, "salt")?);
                pbkdf2_key(pw, &salt).to_vec()
            }
            _ => return Err("Unsupported envelope method".into()),
        };
        let iv = b64_decode_lenient(env_str(env, "iv")?);
        let tag = b64_decode_lenient(env_str(env, "tag")?);
        let ct = b64_decode_lenient(env_str(env, "ciphertext")?);
        let plain = gcm_decrypt(&aes_key, &iv, &tag, &ct)?;
        Ok(parse_or_text(plain))
    }

    pub fn sign_json(&self, target: &mut Value) -> Result<Value> {
        match target {
            Value::Null => Err("target required".into()),
            Value::Array(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items.iter_mut() {
                    match item {
                        Value::Object(o) => {
                            if let Some(s) = o.get(SIG_FIELD) {
                                out.push(s.clone());
                                continue;
                            }
                            let s = self.sign_data(&Value::Object(o.clone()))?;
                            o.insert(SIG_FIELD.into(), Value::String(s.clone()));
                            out.push(Value::String(s));
                        }
                        Value::Array(_) => {
                            let s = self.sign_data(item)?;
                            out.push(Value::String(s));
                        }
                        _ => out.push(Value::Null),
                    }
                }
                Ok(Value::Array(out))
            }
            Value::Object(o) => {
                if let Some(s) = o.get(SIG_FIELD) {
                    return Ok(s.clone());
                }
                let s = self.sign_data(&Value::Object(o.clone()))?;
                o.insert(SIG_FIELD.into(), Value::String(s.clone()));
                Ok(Value::String(s))
            }
            _ => Err("target must be object or array".into()),
        }
    }
}

pub fn verify_json(target: &Value, public_key: Option<&Value>) -> Result<Value> {
    let key = match public_key {
        Some(Value::String(s)) if !s.is_empty() => Some(s.as_str()),
        _ => None,
    };
    let verify_obj = |o: &Map<String, Value>| -> bool {
        let Some(sig) = o.get(SIG_FIELD) else {
            return false;
        };
        let Some(key) = key else { return false };
        let mut payload = o.clone();
        payload.shift_remove(SIG_FIELD);
        let sig = jsjson::js_string(Some(sig));
        verify_bytes(plaintext_of(&Value::Object(payload)).as_bytes(), &sig, key)
    };
    match target {
        Value::Null => Err("target required".into()),
        Value::Array(items) => Ok(Value::Array(
            items
                .iter()
                .map(|i| match i {
                    Value::Object(o) => Value::Bool(verify_obj(o)),
                    _ => Value::Bool(false),
                })
                .collect(),
        )),
        Value::Object(o) => Ok(Value::Bool(verify_obj(o))),
        _ => Err("target must be object or array".into()),
    }
}

enum LoadError {
    Missing,
    Invalid(String),
}

#[cfg(unix)]
fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(data)?;
    f.sync_all()
}

#[cfg(not(unix))]
fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(path)?;
    f.write_all(data)?;
    f.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalize_handles_br_and_crlf() {
        let s = Signer::new(tempfile::tempdir().unwrap().keep().join("k.json"));
        let pk = s.get_public_key().unwrap();
        let mangled = pk.replace('\n', "<br/>");
        assert_eq!(normalize_public_key(&mangled) + "\n", pk);
        let mangled = pk.replace('\n', "&lt;BR &gt;\r\n");
        assert_eq!(normalize_public_key(&mangled) + "\n", pk);
        let oneline = pk.replace('\n', "");
        assert_eq!(normalize_public_key(&oneline) + "\n", pk);
    }

    #[test]
    fn roundtrip_sign_encrypt() {
        let dir = tempfile::tempdir().unwrap();
        let s = Signer::new(dir.path().join("privatekey.json"));
        let pk = s.get_public_key().unwrap();
        assert_eq!(pk, s.get_public_key().unwrap());
        let sig = s.sign_string("hallo").unwrap();
        assert!(verify_bytes(b"hallo", &sig, &pk));
        assert!(!verify_bytes(b"hallo!", &sig, &pk));
        assert!(!verify_bytes(b"hallo", &sig, "garbage"));

        let env = encrypt(&json!("geheim"), &pk).unwrap();
        let out = s.decrypt(env.as_object().unwrap(), None).unwrap();
        assert_eq!(out, json!("geheim"));

        let env = encrypt(&json!({"b": 1, "a": [1, 2]}), "passwort-passwort-passwort").unwrap();
        let out = s
            .decrypt(env.as_object().unwrap(), Some("passwort-passwort-passwort"))
            .unwrap();
        assert_eq!(out, json!({"a": [1, 2], "b": 1}));

        let mut msg = json!({"x": 1, "y": {"z": "ä"}});
        s.sign_json(&mut msg).unwrap();
        assert_eq!(verify_json(&msg, Some(&json!(pk))).unwrap(), json!(true));
        msg["x"] = json!(2);
        assert_eq!(verify_json(&msg, Some(&json!(pk))).unwrap(), json!(false));
    }

    #[test]
    fn invalid_key_file_is_backed_up() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("privatekey.json");
        std::fs::write(&p, "not json").unwrap();
        let s = Signer::new(p.clone());
        s.get_public_key().unwrap();
        let backups = std::fs::read_dir(dir.path())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains("invalid")
            })
            .count();
        assert_eq!(backups, 1);
    }

    #[test]
    fn gid() {
        assert_eq!(generate_gid("abc"), "YWJj");
    }
}
