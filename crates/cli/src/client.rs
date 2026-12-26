//! One way to run commands, whether or not the server is running.
//!
//! A running server is reached over HTTP with the token it left in its data folder. Otherwise the
//! data folder is opened here and the same API code runs inside this process.

use crate::Fail;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use easydb_server::{App, Config};
use serde_json::Value as Json;
use std::path::Path;
use std::time::Duration;
use tower::ServiceExt;

pub enum Client {
    Running {
        api: String,
        dashboard: String,
        token: String,
        http: ureq::Agent,
    },
    Direct {
        api: axum::Router,
        token: String,
        rt: tokio::runtime::Runtime,
    },
}

pub struct Runtime {
    pub api: String,
    pub dashboard: String,
    token: String,
}

/// Reads the details a running server left behind and confirms that it answers.
pub fn running(config: &Config) -> Option<Runtime> {
    let text = std::fs::read_to_string(config.data_dir.join(easydb_server::RUNTIME_FILE)).ok()?;
    let j: Json = serde_json::from_str(&text).ok()?;
    let get = |k: &str| j[k].as_str().map(str::to_string);
    let r = Runtime {
        api: get("api")?,
        dashboard: get("dashboard")?,
        token: get("token")?,
    };
    // A stopped server's port may now belong to another program, so check the token too.
    let ok = agent(2)
        .get(format!("{}/v1/status", r.api))
        .header("Authorization", format!("Bearer {}", r.token))
        .call();
    ok.is_ok_and(|r| r.status() == 200).then_some(r)
}

fn agent(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(seconds)))
        .http_status_as_error(false)
        .build()
        .into()
}

impl Client {
    pub fn connect(config: &Config) -> Result<Client, Fail> {
        if let Some(r) = running(config) {
            return Ok(Client::Running {
                api: r.api,
                dashboard: r.dashboard,
                token: r.token,
                http: agent(3600),
            });
        }
        if !config.data_dir.join("data.edb").exists() {
            return Err(Fail::new("There is no database here yet").hint("Run: easydb init"));
        }
        let token = App::new_token()?;
        let app = App::open(config.clone(), None, &token)?;
        let rt = tokio::runtime::Runtime::new().map_err(|e| Fail::new(e.to_string()))?;
        Ok(Client::Direct {
            api: app.api(),
            token,
            rt,
        })
    }

    fn send(&self, method: &str, path: &str, body: Vec<u8>) -> Result<(u16, Vec<u8>), Fail> {
        let request = |uri: String, token: &str| {
            Request::builder()
                .method(method)
                .uri(uri)
                .header("Authorization", format!("Bearer {token}"))
        };
        match self {
            Client::Running {
                api, token, http, ..
            } => {
                let req = request(format!("{api}{path}"), token)
                    .body(body)
                    .map_err(|e| Fail::new(e.to_string()))?;
                let lost =
                    |e: ureq::Error| Fail::new(format!("The connection to EasyDB failed: {e}"));
                let mut res = http.run(req).map_err(lost)?;
                let status = res.status().as_u16();
                let bytes = res
                    .body_mut()
                    .with_config()
                    .limit(u64::MAX)
                    .read_to_vec()
                    .map_err(lost)?;
                Ok((status, bytes))
            }
            Client::Direct { api, token, rt } => rt.block_on(async {
                let req = request(path.into(), token)
                    .body(Body::from(body))
                    .map_err(|e| Fail::new(e.to_string()))?;
                let res = api
                    .clone()
                    .oneshot(req)
                    .await
                    .unwrap_or_else(|never| match never {});
                let status = res.status().as_u16();
                let bytes = to_bytes(res.into_body(), usize::MAX)
                    .await
                    .map_err(|e| Fail::new(e.to_string()))?;
                Ok((status, bytes.to_vec()))
            }),
        }
    }

    pub fn call(&self, method: &str, path: &str, body: Json) -> Result<Json, Fail> {
        let body = if body.is_null() {
            vec![]
        } else {
            body.to_string().into_bytes()
        };
        let (status, bytes) = self.send(method, path, body)?;
        read(status, &bytes)
    }

    pub fn upload(&self, path: &str, file: &Path) -> Result<Json, Fail> {
        let bytes = std::fs::read(file)
            .map_err(|e| Fail::new(format!("Cannot read {}: {e}", file.display())))?;
        let (status, bytes) = self.send("POST", path, bytes)?;
        read(status, &bytes)
    }

    pub fn download(&self, path: &str) -> Result<Vec<u8>, Fail> {
        let (status, bytes) = self.send("GET", path, vec![])?;
        if status == 200 {
            Ok(bytes)
        } else {
            read(status, &bytes).map(|_| vec![])
        }
    }
}

fn read(status: u16, bytes: &[u8]) -> Result<Json, Fail> {
    let j: Json = serde_json::from_slice(bytes)
        .map_err(|_| Fail::new(format!("EasyDB sent an unexpected answer (HTTP {status})")))?;
    if (200..300).contains(&status) {
        return Ok(j);
    }
    let e = &j["error"];
    let mut f = Fail::new(e["message"].as_str().unwrap_or("Something went wrong"));
    f.hint = e["hint"].as_str().map(Into::into);
    f.position = e["position"]["start"].as_u64().map(|s| {
        (
            s as usize,
            e["position"]["length"].as_u64().unwrap_or(1) as usize,
        )
    });
    Err(f)
}
