use std::net::SocketAddr;
use std::sync::Arc;
use tauri::{AppHandle, Runtime};
use tiny_http::{Header, Method, Response, Server, StatusCode};

fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).expect("valid header")
}

fn percent_decode(p: &str) -> Option<String> {
    crate::jsjson::decode_uri_component(p)
}

fn mime_for(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "webp" => "image/webp",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "md" => "text/markdown; charset=utf-8",
        "txt" | "version" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn not_found(method: &str, path: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let body = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>Error</title>\n</head>\n<body>\n<pre>Cannot {method} {}</pre>\n</body>\n</html>\n",
        html_escape(path)
    );
    Response::from_data(body.into_bytes())
        .with_status_code(StatusCode(404))
        .with_header(header("Content-Type", "text/html; charset=utf-8"))
        .with_header(header("Access-Control-Allow-Origin", "*"))
        .with_header(header("X-Content-Type-Options", "nosniff"))
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn start<R: Runtime>(app: &AppHandle<R>) -> std::io::Result<String> {
    let server = Server::http("127.0.0.1:0").map_err(std::io::Error::other)?;
    let port = match server.server_addr() {
        tiny_http::ListenAddr::IP(SocketAddr::V4(a)) => a.port(),
        tiny_http::ListenAddr::IP(SocketAddr::V6(a)) => a.port(),
        #[allow(unreachable_patterns)]
        _ => 0,
    };
    let server = Arc::new(server);

    for _ in 0..4 {
        let server = server.clone();
        let app = app.clone();
        std::thread::spawn(move || {
            let resolver = app.asset_resolver();
            for req in server.incoming_requests() {
                let method = req.method().clone();
                let raw = req.url().to_string();
                let path_only = raw.split(['?', '#']).next().unwrap_or("/").to_string();

                if !matches!(method, Method::Get | Method::Head) {
                    if method == Method::Options {
                        let r = Response::empty(204)
                            .with_header(header("Access-Control-Allow-Origin", "*"))
                            .with_header(header(
                                "Access-Control-Allow-Methods",
                                "GET,HEAD,PUT,PATCH,POST,DELETE",
                            ))
                            .with_header(header("Vary", "Access-Control-Request-Headers"));
                        let _ = req.respond(r);
                    } else {
                        let _ = req.respond(not_found(method.as_str(), &path_only));
                    }
                    continue;
                }

                let Some(decoded) = percent_decode(&path_only) else {
                    let _ = req.respond(not_found(method.as_str(), &path_only));
                    continue;
                };
                if decoded
                    .split('/')
                    .any(|seg| seg == ".." || seg.contains('\\'))
                {
                    let _ = req.respond(not_found(method.as_str(), &path_only));
                    continue;
                }

                let mut key = decoded.trim_start_matches('/').to_string();
                if key.is_empty() || key.ends_with('/') {
                    key.push_str("index.html");
                }

                match resolver.get(key.clone()) {
                    Some(asset) => {
                        let mime = mime_for(&key);
                        let mut r = Response::from_data(if method == Method::Head {
                            vec![]
                        } else {
                            asset.bytes
                        })
                        .with_header(header("Content-Type", mime))
                        .with_header(header("Access-Control-Allow-Origin", "*"))
                        .with_header(header("Cache-Control", "public, max-age=0"));
                        if let Some(csp) = asset.csp_header {
                            r = r.with_header(header("Content-Security-Policy", &csp));
                        }
                        let _ = req.respond(r);
                    }
                    None => {
                        let dir_index = format!("{}/index.html", key.trim_end_matches('/'));
                        if !key.ends_with("index.html") && resolver.get(dir_index).is_some() {
                            let r = Response::empty(301)
                                .with_header(header("Location", &format!("{path_only}/")))
                                .with_header(header("Access-Control-Allow-Origin", "*"));
                            let _ = req.respond(r);
                        } else {
                            let _ = req.respond(not_found(method.as_str(), &path_only));
                        }
                    }
                }
            }
        });
    }

    Ok(format!("http://127.0.0.1:{port}"))
}
