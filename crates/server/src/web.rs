//! Serves the exported dashboard that was built into the binary.

use axum::body::Body;
use axum::http::{HeaderValue, Response, StatusCode, Uri, header};
use base64::Engine;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

const MISSING: &str = "<!doctype html><title>EasyDB</title><p>This EasyDB binary was built without the dashboard. \
Build it with <code>npm --prefix dashboard run build</code>, then rebuild EasyDB. The API is running normally.</p>";

pub fn built() -> bool {
    !ASSETS.is_empty()
}

fn assets() -> &'static HashMap<&'static str, &'static [u8]> {
    static MAP: OnceLock<HashMap<&str, &[u8]>> = OnceLock::new();
    MAP.get_or_init(|| ASSETS.iter().copied().collect())
}

/// Allows only our own scripts: files we serve, plus the exact inline scripts in this page.
fn policy(html: &str) -> String {
    let mut hashes = String::new();
    for part in html.split("<script").skip(1) {
        let Some((attrs, rest)) = part.split_once('>') else {
            continue;
        };
        if attrs.contains("src=") {
            continue;
        }
        let code = rest.split("</script>").next().unwrap_or("");
        hashes += &format!(
            " 'sha256-{}'",
            base64::engine::general_purpose::STANDARD.encode(Sha256::digest(code))
        );
    }
    format!(
        "default-src 'self'; script-src 'self'{hashes}; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
         font-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
    )
}

pub async fn serve(uri: Uri) -> Response<Body> {
    let path = uri.path().trim_matches('/');
    let html = if path.is_empty() {
        "index.html".to_string()
    } else {
        format!("{path}.html")
    };
    let nested = format!("{path}/index.html");
    let hit = [path, &html, &nested]
        .into_iter()
        .find_map(|p| assets().get_key_value(p));
    let (status, name, body) = match hit {
        Some((n, b)) => (StatusCode::OK, *n, *b),
        None if !built() => (StatusCode::NOT_FOUND, "missing.html", MISSING.as_bytes()),
        None => (
            StatusCode::NOT_FOUND,
            "404.html",
            assets().get("404.html").copied().unwrap_or(b"Not found"),
        ),
    };
    let kind = match name.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };
    let mut r = Response::new(Body::from(body));
    *r.status_mut() = status;
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    let cache = if name.starts_with("_next/static/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    if kind.starts_with("text/html")
        && let Ok(v) = HeaderValue::from_str(&policy(&String::from_utf8_lossy(body)))
    {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    r
}
