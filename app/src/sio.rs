use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::time::Duration;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

pub struct SioClient {
    ws: Ws,
    next_ack: u64,
}

fn ws_url(base: &str) -> String {
    let base = base.trim_end_matches('/');
    let base = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        base.to_string()
    };
    format!("{base}/socket.io/?EIO=4&transport=websocket")
}

impl SioClient {
    pub async fn connect(base: &str, wait: Duration) -> Result<Self, String> {
        let url = ws_url(base);
        let (ws, _) = timeout(wait, tokio_tungstenite::connect_async(url.as_str()))
            .await
            .map_err(|_| format!("socket connect timeout ({url})"))?
            .map_err(|e| format!("socket connect failed ({url}): {e}"))?;
        let mut client = SioClient { ws, next_ack: 0 };

        let open = client.next_text(wait).await?;
        if !open.starts_with('0') {
            return Err(format!("unexpected engine.io open packet: {open}"));
        }
        client.send("40").await?;
        loop {
            let msg = client.next_text(wait).await?;
            if msg.starts_with("40") {
                return Ok(client);
            }
            if msg.starts_with("44") {
                return Err(format!("namespace connect refused: {msg}"));
            }
        }
    }

    async fn send(&mut self, text: &str) -> Result<(), String> {
        self.ws
            .send(Message::Text(text.to_string().into()))
            .await
            .map_err(|e| format!("socket send failed: {e}"))
    }

    async fn next_text(&mut self, wait: Duration) -> Result<String, String> {
        loop {
            let msg = timeout(wait, self.ws.next())
                .await
                .map_err(|_| "socket read timeout".to_string())?
                .ok_or_else(|| "socket closed".to_string())?
                .map_err(|e| format!("socket read failed: {e}"))?;
            match msg {
                Message::Text(t) => {
                    let t = t.to_string();
                    if t == "2" {
                        self.send("3").await?;
                        continue;
                    }
                    if t.starts_with('1') {
                        return Err("socket closed by server".into());
                    }
                    return Ok(t);
                }
                Message::Ping(p) => {
                    let _ = self.ws.send(Message::Pong(p)).await;
                }
                Message::Close(_) => return Err("socket closed".into()),
                _ => {}
            }
        }
    }

    pub async fn emit_with_ack(
        &mut self,
        event: &str,
        data: &Value,
        wait: Duration,
    ) -> Result<Value, String> {
        let id = self.next_ack;
        self.next_ack += 1;
        let payload = serde_json::to_string(&Value::Array(vec![
            Value::String(event.into()),
            data.clone(),
        ]))
        .map_err(|e| e.to_string())?;
        self.send(&format!("42{id}{payload}")).await?;

        let prefix = format!("43{id}");
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                return Err(format!("no answer to {event}"));
            }
            let msg = self.next_text(left).await?;
            if let Some(rest) = msg.strip_prefix(&prefix) {
                if rest.starts_with('[') {
                    let args: Value =
                        serde_json::from_str(rest).map_err(|e| format!("bad ack: {e}"))?;
                    return Ok(args.get(0).cloned().unwrap_or(Value::Null));
                }
            }
        }
    }

    pub async fn close(mut self) {
        let _ = self.send("41").await;
        let _ = self.ws.close(None).await;
    }
}

#[cfg(test)]
mod tests {
    use super::ws_url;

    #[test]
    fn urls() {
        assert_eq!(
            ws_url("https://a.b/"),
            "wss://a.b/socket.io/?EIO=4&transport=websocket"
        );
        assert_eq!(
            ws_url("http://localhost:2052"),
            "ws://localhost:2052/socket.io/?EIO=4&transport=websocket"
        );
    }
}
