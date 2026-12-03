use dcts_client_lib::{crypto, jsjson, store};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::BufRead;

fn main() {
    let stdin = std::io::stdin();
    let mut stores: HashMap<String, store::Store> = HashMap::new();
    for line in stdin.lock().lines() {
        let req: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let op = req["op"].as_str().unwrap();
        let keyfile = req["keyfile"].as_str().unwrap_or("").to_string();
        let signer = crypto::Signer::new(keyfile.into());
        let r: Result<Value, String> = (|| -> Result<Value, String> {
            Ok(match op {
                "publicKey" => json!(signer.get_public_key()?),
                "gid" => json!(crypto::generate_gid(req["s"].as_str().unwrap())),
                "stable" => json!(jsjson::stable_stringify(&req["v"])),
                "stringify" => json!(jsjson::stringify(&req["v"], req["indent"].as_str())),
                "normalize" => json!(crypto::normalize_public_key(req["s"].as_str().unwrap())),
                "signString" => json!(signer.sign_string(req["s"].as_str().unwrap())?),
                "verifyString" => json!(crypto::verify_bytes(
                    req["s"].as_str().unwrap().as_bytes(),
                    req["sig"].as_str().unwrap(),
                    req["key"].as_str().unwrap()
                )),
                "signJson" => {
                    let mut v = req["v"].clone();
                    signer.sign_json(&mut v)?;
                    v
                }
                "verifyJson" => crypto::verify_json(&req["v"], Some(&req["key"]))?,
                "encrypt" => crypto::encrypt(&req["v"], req["key"].as_str().unwrap())?,
                "decrypt" => signer.decrypt(req["env"].as_object().unwrap(), req["pw"].as_str())?,
                "store" => {
                    let dir = req["dir"].as_str().unwrap().to_string();
                    let st = stores
                        .entry(dir.clone())
                        .or_insert_with(|| store::Store::init(dir.into()).unwrap());
                    let a = &req["args"];
                    let s = |i: usize| a[i].as_str().unwrap_or("").to_string();
                    match req["method"].as_str().unwrap() {
                        "saveChat" => {
                            st.save_chat(&s(0), a[1].clone())?;
                            Value::Null
                        }
                        "saveMessage" => {
                            st.save_message(&s(0), &jsjson::js_string(Some(&a[1])), a[2].clone())?;
                            Value::Null
                        }
                        "getChat" => st.get_chat(&s(0))?,
                        "getChats" => st.get_chats()?,
                        "getMessages" => st.get_messages(&s(0), a.get(1), a.get(2))?,
                        "getChatLastMessage" => st.get_chat_last_message(&s(0))?,
                        "getChatsUnread" => st.get_chats_unread()?,
                        "deleteChat" => json!(st.delete_chat(&s(0))?),
                        "serverSave" => {
                            st.save_server(&s(0), a.get(1), a.get(2).and_then(|v| v.as_bool()))?;
                            Value::Null
                        }
                        "getServer" => st.get_server(&s(0)),
                        "getServers" => st.get_servers()?,
                        "deleteServer" => {
                            st.delete_server(&s(0))?;
                            Value::Null
                        }
                        "setHomeServer" => {
                            st.set_home_server(a[0].clone())?;
                            Value::Null
                        }
                        "getHomeServer" => st.get_home_server(),
                        "saveSession" => {
                            st.save_session(&s(0), a[1].clone())?;
                            Value::Null
                        }
                        "getSession" => st.get_session(&s(0)),
                        "deleteSession" => {
                            st.delete_session(&s(0))?;
                            Value::Null
                        }
                        "userSet" => {
                            st.user_set(&s(0), a[1].clone())?;
                            Value::Null
                        }
                        "saveSetting" => {
                            st.save_setting(&s(0), a[1].clone())?;
                            Value::Null
                        }
                        m => panic!("{m}"),
                    }
                }
                _ => panic!("op"),
            })
        })();
        let out = match r {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"err": e}),
        };
        let line = serde_json::to_string(&out).unwrap();
        println!(
            "{}",
            line.replace('\u{2028}', "\\u2028")
                .replace('\u{2029}', "\\u2029")
        );
    }
}
