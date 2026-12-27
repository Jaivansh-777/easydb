//! The HTTP API over a real socket: authentication, permissions, limits and every route group.
use easydb_server::{Config, Server};
use serde_json::{Value as Json, json};
use std::io::{Read, Write};
use std::net::TcpStream;

struct Running {
    api: String,
    dashboard: String,
    admin: String,
    local: String,
    dir: tempfile::TempDir,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// The running configuration, and the file it is saved to.
struct Setup {
    config: Config,
    config_path: Option<std::path::PathBuf>,
}
impl std::ops::Deref for Setup {
    type Target = Config;
    fn deref(&self) -> &Config {
        &self.config
    }
}
impl std::ops::DerefMut for Setup {
    fn deref_mut(&mut self) -> &mut Config {
        &mut self.config
    }
}

fn start_with(dir: tempfile::TempDir, change: impl FnOnce(&mut Setup)) -> Running {
    let config = Config {
        data_dir: dir.path().join("data"),
        api_port: 0,
        dashboard_port: 0,
        ..Config::default()
    };
    let mut setup = Setup {
        config,
        config_path: None,
    };
    change(&mut setup);
    let Setup {
        config,
        config_path,
    } = setup;
    let data = config.data_dir.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let s = Server::start(config, config_path).await.unwrap();
            let key = s.app().first_key().unwrap().unwrap_or_default();
            tx.send((s.api_url().unwrap(), s.dashboard_url().unwrap(), key))
                .unwrap();
            s.run().await.unwrap();
        });
    });
    let (api, dashboard, admin) = rx.recv().unwrap();
    let info: Json =
        serde_json::from_str(&std::fs::read_to_string(data.join("server.json")).unwrap()).unwrap();
    let strip = |u: String| u.replace("http://", "").replace("localhost", "127.0.0.1");
    Running {
        api: strip(api),
        dashboard: strip(dashboard),
        admin,
        local: info["token"].as_str().unwrap().into(),
        dir,
        thread: Some(thread),
    }
}

fn start() -> Running {
    start_with(tempfile::tempdir().unwrap(), |_| {})
}

struct Res {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Res {
    fn json(&self) -> Json {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|_| panic!("not JSON: {}", String::from_utf8_lossy(&self.body)))
    }
    fn code(&self) -> String {
        self.json()["error"]["code"].as_str().unwrap_or("").into()
    }
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| {
            l.split_once(':')
                .filter(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.trim())
        })
    }
}

fn raw(addr: &str, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Res {
    let mut s = TcpStream::connect(addr).unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req += &format!("{k}: {v}\r\n");
    }
    s.write_all((req + "\r\n").as_bytes()).unwrap();
    let _ = s.write_all(body);
    let mut out = vec![];
    let _ = s.read_to_end(&mut out);
    let split = out
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("a response");
    let head = String::from_utf8_lossy(&out[..split]).into_owned();
    let mut body = out[split + 4..].to_vec();
    if head.to_lowercase().contains("transfer-encoding: chunked") {
        let (mut rest, mut joined) = (&body[..], vec![]);
        loop {
            let eol = rest.windows(2).position(|w| w == b"\r\n").unwrap();
            let n = usize::from_str_radix(std::str::from_utf8(&rest[..eol]).unwrap(), 16).unwrap();
            if n == 0 {
                break;
            }
            joined.extend_from_slice(&rest[eol + 2..eol + 2 + n]);
            rest = &rest[eol + 4 + n..];
        }
        body = joined;
    }
    Res {
        status: head.split(' ').nth(1).unwrap().parse().unwrap(),
        head,
        body,
    }
}

impl Running {
    fn call(&self, key: &str, method: &str, path: &str, body: Json) -> Res {
        let auth = format!("Bearer {key}");
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        raw(
            &self.api,
            method,
            path,
            &[
                ("Authorization", &auth),
                ("Content-Type", "application/json"),
            ],
            body.as_bytes(),
        )
    }
    fn ok(&self, method: &str, path: &str, body: Json) -> Json {
        let r = self.call(&self.admin, method, path, body);
        assert_eq!(
            r.status,
            200,
            "{method} {path}: {}",
            String::from_utf8_lossy(&r.body)
        );
        r.json()
    }
    fn query(&self, key: &str, text: &str) -> Res {
        self.call(key, "POST", "/v1/query", json!({ "query": text }))
    }
    fn key(&self, permissions: Json) -> String {
        self.ok(
            "POST",
            "/v1/keys",
            json!({ "name": "test", "permissions": permissions }),
        )["secret"]
            .as_str()
            .unwrap()
            .into()
    }
    fn stop(mut self) -> tempfile::TempDir {
        assert_eq!(
            self.call(&self.local, "POST", "/v1/shutdown", Json::Null)
                .status,
            200
        );
        self.thread.take().unwrap().join().unwrap();
        self.dir
    }
}

#[test]
fn records_from_start_to_finish_and_after_a_restart() {
    let s = start();
    s.ok("POST", "/v1/collections", json!({"name": "customers", "fields": [{"name": "email", "type": "string", "unique": true}]}));
    let r = s.ok(
        "POST",
        "/v1/collections/customers/records",
        json!({"name": "Rahul", "email": "r@x.in"}),
    );
    let id = r["id"].as_str().unwrap().to_string();
    let path = format!("/v1/collections/customers/records/{id}");
    assert_eq!(s.ok("GET", &path, Json::Null)["name"], "Rahul");
    assert_eq!(
        s.ok("PATCH", &path, json!({"set": {"address.city": "Sirsa"}}))["address"]["city"],
        "Sirsa"
    );
    assert_eq!(
        s.ok(
            "POST",
            "/v1/collections/customers/records",
            json!([{"name": "A"}, {"name": "B"}])
        )["count"],
        2
    );

    let bad = s.call(
        &s.admin,
        "POST",
        "/v1/collections/customers/records",
        json!([{"name": "C"}, {"name": "D", "email": "r@x.in"}]),
    );
    assert_eq!((bad.status, bad.code().as_str()), (409, "UNIQUE_VIOLATION"));
    assert_eq!(
        s.ok("POST", "/v1/collections/customers/count", json!({}))["count"],
        3,
        "half of a list was added"
    );

    let q = s.ok(
        "POST",
        "/v1/collections/customers/query",
        json!({"where": {"field": "email", "op": "is", "value": "r@x.in"}, "select": ["name"]}),
    );
    assert_eq!(q["records"], json!([{"id": id, "name": "Rahul"}]));
    assert_eq!(q["plan"], "Used the index on email");
    let e = s
        .query(&s.admin, "show customers where city is Sirsa")
        .json();
    assert_eq!(e["error"]["position"], json!({"start": 29, "length": 5}));
    let p = s.ok(
        "POST",
        "/v1/query",
        json!({"query": "show customers where name is :n", "params": {"n": "A"}}),
    );
    assert_eq!(p["records"].as_array().unwrap().len(), 1);

    let b = json!({"operations": [
        {"op": "add", "collection": "customers", "record": {"name": "E"}},
        {"op": "update", "collection": "customers", "id": id, "set": {"name": "Changed"}},
        {"op": "add", "collection": "nowhere", "record": {}},
    ]});
    let r = s.call(&s.admin, "POST", "/v1/batch", b.clone());
    assert_eq!(r.status, 404);
    assert!(
        r.json()["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Operation 3 failed, so nothing was changed")
    );
    assert_eq!(s.ok("GET", &path, Json::Null)["name"], "Rahul");

    assert_eq!(
        s.call(
            &s.admin,
            "GET",
            "/v1/collections/customers/records/nope",
            Json::Null
        )
        .code(),
        "RECORD_NOT_FOUND"
    );
    assert_eq!(
        s.call(
            &s.admin,
            "POST",
            "/v1/collections/customers/delete",
            json!({})
        )
        .status,
        400,
        "deleting everything needs all: true"
    );
    assert_eq!(
        s.ok(
            "POST",
            "/v1/collections/customers/delete",
            json!({"where": {"field": "name", "op": "is", "value": "A"}})
        )["count"],
        1
    );

    let admin = s.admin.clone();
    let dir = s.stop();
    assert!(!dir.path().join("data/server.json").exists());
    let s = start_with(dir, |_| {});
    let r = s.call(&admin, "GET", &path, Json::Null);
    assert_eq!(
        (r.status, r.json()["name"].clone()),
        (200, json!("Rahul")),
        "data and keys survive a restart"
    );
    s.stop();
}

#[test]
fn keys_only_do_what_they_are_allowed_to() {
    let s = start();
    for c in ["leads", "secrets"] {
        s.ok("POST", "/v1/collections", json!({ "name": c }));
        s.ok(
            "POST",
            &format!("/v1/collections/{c}/records"),
            json!({"id": "1", "phone": "555"}),
        );
    }
    let form = s.key(json!({"leads": ["create"]}));
    assert_eq!(
        s.call(
            &form,
            "POST",
            "/v1/collections/leads/records",
            json!({"name": "A"})
        )
        .status,
        200
    );
    for (method, path, body) in [
        ("GET", "/v1/collections/leads/records/1", Json::Null),
        ("POST", "/v1/collections/leads/query", json!({})),
        ("POST", "/v1/collections/leads/count", json!({})),
        (
            "PATCH",
            "/v1/collections/leads/records/1",
            json!({"set": {"a": 1}}),
        ),
        ("DELETE", "/v1/collections/leads/records/1", Json::Null),
        ("POST", "/v1/collections/leads/delete", json!({"all": true})),
        ("POST", "/v1/collections/secrets/records", json!({"a": 1})),
        ("GET", "/v1/collections/secrets", Json::Null),
        ("POST", "/v1/query", json!({"query": "show secrets"})),
        ("POST", "/v1/query", json!({"query": "delete all leads"})),
        ("POST", "/v1/query", json!({"query": "add thing with a 1"})),
        (
            "POST",
            "/v1/batch",
            json!({"operations": [{"op": "add", "collection": "leads", "record": {}}, {"op": "delete", "collection": "secrets", "id": "1"}]}),
        ),
        ("POST", "/v1/collections", json!({"name": "x"})),
        ("PATCH", "/v1/collections/leads", json!({"strict": true})),
        ("DELETE", "/v1/collections/leads", Json::Null),
        (
            "PUT",
            "/v1/collections/leads/fields/a",
            json!({"type": "string"}),
        ),
        ("DELETE", "/v1/collections/leads/fields/a", Json::Null),
        ("GET", "/v1/keys", Json::Null),
        ("POST", "/v1/keys", json!({"name": "x", "admin": true})),
        (
            "PATCH",
            "/v1/keys/x",
            json!({"permissions": {"*": ["read"]}}),
        ),
        ("DELETE", "/v1/keys/x", Json::Null),
        ("GET", "/v1/activity", Json::Null),
        ("POST", "/v1/check", Json::Null),
        ("GET", "/v1/settings", Json::Null),
        ("PATCH", "/v1/settings", json!({"rateLimitPerMinute": 5})),
        ("GET", "/v1/backups", Json::Null),
        ("POST", "/v1/backups", Json::Null),
        ("GET", "/v1/backups/x.easydb", Json::Null),
        ("DELETE", "/v1/backups/x.easydb", Json::Null),
        ("POST", "/v1/backups/x.easydb/restore", Json::Null),
        ("POST", "/v1/backups/upload", json!({})),
        ("POST", "/v1/shutdown", Json::Null),
    ] {
        let r = s.call(&form, method, path, body);
        assert_eq!(
            (r.status, r.code().as_str()),
            (403, "FORBIDDEN"),
            "{method} {path}"
        );
        assert_eq!(
            s.call("", method, path, Json::Null).status,
            401,
            "{method} {path} without a key"
        );
    }
    assert_eq!(
        s.ok("POST", "/v1/collections/leads/count", json!({}))["count"],
        2,
        "a refused batch changed something"
    );
    let seen = s.call(&form, "GET", "/v1/collections", Json::Null).json();
    assert_eq!(seen["collections"].as_array().unwrap().len(), 1);
    assert_eq!(
        s.call(&form, "GET", "/v1/status", Json::Null)
            .json()
            .get("dataDir"),
        None
    );

    // `secret` would find `secrets`, but the answer must be the same as for a name that finds nothing.
    let answer = |q: &str| s.query(&form, q).json();
    assert_eq!(answer("show secret"), answer("show nothing"));

    // Without read access, a write must not reveal what is stored.
    let blind = s.key(json!({"leads": ["update", "delete"]}));
    let r = s.call(
        &blind,
        "PATCH",
        "/v1/collections/leads/records/1",
        json!({"set": {"seen": true}}),
    );
    assert_eq!(r.json(), json!({"id": "1"}));
    let probe =
        json!({"where": {"field": "phone", "op": "starts with", "value": "5"}, "set": {"a": 1}});
    assert_eq!(
        s.call(&blind, "POST", "/v1/collections/leads/update", probe)
            .status,
        403
    );

    // Names of other collections are not suggested.
    let all = s.key(json!({"*": ["read"]}));
    assert!(
        s.query(&all, "show secret_things").json()["error"]
            .get("hint")
            .is_none()
    );
    s.stop();
}

#[test]
fn keys_are_hashed_changed_and_revoked() {
    let s = start();
    s.ok("POST", "/v1/collections", json!({"name": "a"}));
    let made = s.ok(
        "POST",
        "/v1/keys",
        json!({"name": "site", "permissions": {"a": ["read"]}}),
    );
    let (secret, id) = (
        made["secret"].as_str().unwrap(),
        made["id"].as_str().unwrap(),
    );
    assert!(
        !s.ok("GET", "/v1/keys", Json::Null)
            .to_string()
            .contains("secret")
    );
    for file in ["data/system/data.edb", "data/system/wal.log"] {
        let bytes = std::fs::read(s.dir.path().join(file)).unwrap();
        for k in [secret, &s.admin] {
            let tail = k.rsplit('_').next().unwrap().as_bytes();
            assert!(
                !bytes.windows(tail.len()).any(|w| w == tail),
                "a key was stored in plain text in {file}"
            );
        }
    }
    let read = || {
        s.call(secret, "POST", "/v1/collections/a/query", json!({}))
            .status
    };
    assert_eq!(read(), 200);
    s.ok(
        "PATCH",
        &format!("/v1/keys/{id}"),
        json!({"permissions": {"a": ["create"]}}),
    );
    assert_eq!(read(), 403);
    s.ok("DELETE", &format!("/v1/keys/{id}"), Json::Null);
    assert_eq!(read(), 401);
    let admin_id = s.admin.split('_').nth(1).unwrap().to_string();
    assert_eq!(
        s.call(
            &s.admin,
            "DELETE",
            &format!("/v1/keys/{admin_id}"),
            Json::Null
        )
        .code(),
        "LAST_ADMIN_KEY"
    );
    for bad in [
        json!({"name": "x"}),
        json!({"name": "", "admin": true}),
        json!({"name": "x", "permissions": {"a": ["fly"]}}),
        json!({"name": "x", "admin": true, "permissions": {"a": ["read"]}}),
    ] {
        assert_eq!(s.call(&s.admin, "POST", "/v1/keys", bad).status, 400);
    }
    s.ok("GET", "/v1/status", Json::Null);
    let log = s.ok("GET", "/v1/activity", Json::Null);
    let requests = log["requests"].to_string();
    assert!(requests.contains("/v1/collections/a/query") && !requests.contains("/v1/status"));
    let events = log["events"].to_string();
    assert!(events.contains("Revoked API key") && !events.contains(secret));
    s.stop();
}

#[test]
fn limits_are_enforced() {
    let s = start_with(tempfile::tempdir().unwrap(), |c| {
        c.rate_limit_per_minute = 30;
        c.max_body_mb = 1;
    });
    s.ok("POST", "/v1/collections", json!({"name": "a"}));
    let big = s.call(
        &s.admin,
        "POST",
        "/v1/collections/a/records",
        json!({"t": "x".repeat(2 << 20)}),
    );
    assert_eq!((big.status, big.code().as_str()), (413, "TOO_LARGE"));
    let auth = format!("Bearer {}", s.admin);
    let r = raw(
        &s.api,
        "POST",
        "/v1/query",
        &[("Authorization", &auth)],
        b"{not json",
    );
    assert_eq!((r.status, r.code().as_str()), (400, "BAD_REQUEST"));
    let deep = format!("{}1{}", "[".repeat(100_000), "]".repeat(100_000));
    assert_eq!(
        raw(
            &s.api,
            "POST",
            "/v1/query",
            &[("Authorization", &auth)],
            deep.as_bytes()
        )
        .status,
        400
    );
    let limited = (0..40)
        .map(|_| s.query(&s.admin, "count a"))
        .find(|r| r.status == 429)
        .expect("a rate limit");
    assert!(limited.header("retry-after").is_some());

    // Guessing keys is slowed down, but it cannot lock out someone with a correct key.
    let other = s
        .call(
            &s.local,
            "POST",
            "/v1/keys",
            json!({"name": "b", "permissions": {"a": ["read"]}}),
        )
        .json()["secret"]
        .as_str()
        .unwrap()
        .to_string();
    let codes: Vec<_> = (0..25)
        .map(|_| s.query("edb_x_y", "count a").status)
        .collect();
    assert_eq!((codes[0], codes[24]), (401, 429));
    assert_eq!(s.query(&other, "count a").status, 200);
}

#[test]
fn browsers_are_kept_at_a_distance() {
    let s = start_with(tempfile::tempdir().unwrap(), |c| {
        c.allowed_origins = vec!["https://shop.example".into()]
    });
    s.ok("POST", "/v1/collections", json!({"name": "products"}));
    let public = s.key(json!({"products": ["read"]}));
    let from = |key: &str, origin: &str| {
        let auth = format!("Bearer {key}");
        raw(
            &s.api,
            "POST",
            "/v1/collections/products/query",
            &[("Authorization", &auth), ("Origin", origin)],
            b"{}",
        )
    };
    let good = from(&public, "https://shop.example");
    assert_eq!(
        (good.status, good.header("access-control-allow-origin")),
        (200, Some("https://shop.example"))
    );
    assert_eq!(
        from(&public, "https://evil.example").header("access-control-allow-origin"),
        None
    );
    assert_eq!(
        from(&s.admin, "https://shop.example").code(),
        "ADMIN_KEY_IN_BROWSER"
    );
    let pre = |o| raw(&s.api, "OPTIONS", "/v1/query", &[("Origin", o)], b"");
    assert!(
        pre("https://shop.example")
            .header("access-control-allow-origin")
            .is_some()
    );
    assert!(
        pre("https://evil.example")
            .header("access-control-allow-origin")
            .is_none()
    );

    // Dashboard: a cookie works only together with a header other sites cannot send.
    let d = &s.dashboard;
    let key = json!({"key": s.admin}).to_string();
    assert_eq!(raw(d, "POST", "/session", &[], key.as_bytes()).status, 403);
    let ours = ("X-EasyDB-Dashboard", "1");
    assert_eq!(
        raw(
            d,
            "POST",
            "/session",
            &[ours],
            json!({"key": public}).to_string().as_bytes()
        )
        .status,
        403
    );
    let r = raw(d, "POST", "/session", &[ours], key.as_bytes());
    let set = r.header("set-cookie").unwrap().to_string();
    assert!(set.contains("HttpOnly") && set.contains("SameSite=Strict"));
    let cookie = ("Cookie", set.split(';').next().unwrap());
    assert_eq!(raw(d, "GET", "/v1/keys", &[ours, cookie], b"").status, 200);
    assert_eq!(raw(d, "GET", "/v1/keys", &[cookie], b"").status, 403);
    assert_eq!(raw(d, "GET", "/v1/keys", &[ours], b"").status, 401);
    let auth = format!("Bearer {}", s.admin);
    assert_eq!(
        raw(d, "GET", "/v1/keys", &[ours, ("Authorization", &auth)], b"").status,
        401,
        "the dashboard port takes no API keys"
    );
    assert_eq!(
        raw(
            d,
            "OPTIONS",
            "/v1/keys",
            &[("Origin", "https://shop.example")],
            b""
        )
        .header("access-control-allow-origin"),
        None
    );
    // A one-time link signs in without a key. Only the local command line can make one.
    assert_eq!(
        s.call(&s.admin, "POST", "/v1/login-code", Json::Null)
            .status,
        403
    );
    let made = s
        .call(&s.local, "POST", "/v1/login-code", Json::Null)
        .json();
    let code = json!({"code": made["code"]}).to_string();
    let r = raw(d, "POST", "/session", &[ours], code.as_bytes());
    let set = r.header("set-cookie").unwrap().to_string();
    let linked = ("Cookie", set.split(';').next().unwrap());
    assert_eq!(raw(d, "GET", "/v1/keys", &[ours, linked], b"").status, 200);
    assert_eq!(
        raw(d, "POST", "/v1/login-code", &[ours, linked], b"").status,
        403,
        "a session cannot make more links"
    );
    assert_eq!(
        raw(d, "POST", "/session", &[ours], code.as_bytes()).status,
        401
    );
    assert_eq!(
        raw(d, "POST", "/session", &[ours], b"{\"code\":\"\"}").status,
        401
    );

    raw(d, "DELETE", "/session", &[ours, cookie], b"");
    assert_eq!(raw(d, "GET", "/v1/keys", &[ours, cookie], b"").status, 401);
    s.stop();
}

#[test]
fn backups_restore_everything_except_access() {
    let s = start();
    s.query(&s.admin, "add customer with name \"A\"");
    let name = s.ok("POST", "/v1/backups", Json::Null)["name"]
        .as_str()
        .unwrap()
        .to_string();
    let auth = format!("Bearer {}", s.admin);
    let file = raw(
        &s.api,
        "GET",
        &format!("/v1/backups/{name}"),
        &[("Authorization", &auth)],
        b"",
    );
    assert_eq!((file.status, file.body.len() % 8192), (200, 0));
    s.query(&s.admin, "delete all customers");
    let later = s.key(json!({"customers": ["read"]}));

    let r = s.ok("POST", &format!("/v1/backups/{name}/restore"), Json::Null);
    assert_eq!(r["records"], 1);
    assert_eq!(
        s.query(&later, "count customers").json()["count"],
        1,
        "a key made after the backup still works"
    );
    let undo = r["previousDataSavedAs"].as_str().unwrap();
    s.ok("POST", &format!("/v1/backups/{undo}/restore"), Json::Null);
    assert_eq!(
        s.query(&s.admin, "count customers").json()["count"],
        0,
        "the restore can be undone"
    );

    let up = raw(
        &s.api,
        "POST",
        "/v1/backups/upload",
        &[("Authorization", &auth)],
        &file.body,
    )
    .json();
    s.ok(
        "POST",
        &format!("/v1/backups/{}/restore", up["name"].as_str().unwrap()),
        Json::Null,
    );
    assert_eq!(s.query(&s.admin, "count customers").json()["count"], 1);
    let junk = raw(
        &s.api,
        "POST",
        "/v1/backups/upload",
        &[("Authorization", &auth)],
        b"junk",
    )
    .json();
    assert_eq!(
        s.call(
            &s.admin,
            "POST",
            &format!("/v1/backups/{}/restore", junk["name"].as_str().unwrap()),
            Json::Null
        )
        .code(),
        "BAD_BACKUP"
    );
    assert_eq!(s.query(&s.admin, "count customers").json()["count"], 1);
    for path in [
        "..%2Fdata.edb",
        "..%2F..%2Fx.easydb",
        "a%2Fb.easydb",
        ".easydb",
        "%00.easydb",
    ] {
        assert_eq!(
            s.call(&s.admin, "GET", &format!("/v1/backups/{path}"), Json::Null)
                .status,
            400,
            "{path}"
        );
    }
    assert_eq!(s.ok("POST", "/v1/check", Json::Null)["ok"], true);
    assert_eq!(s.call(&s.admin, "GET", "/nope", Json::Null).status, 404);
    s.stop();
}

#[test]
fn settings_change_while_running() {
    let s = start();
    assert_eq!(
        s.ok(
            "PATCH",
            "/v1/settings",
            json!({"allowedOrigins": ["https://a.example"]})
        )["allowedOrigins"],
        json!(["https://a.example"])
    );
    for bad in [
        json!({"allowedOrigins": ["*"]}),
        json!({"allowedOrigins": ["https://a.example/path"]}),
        json!({"dataDir": "/etc"}),
        json!({"rateLimitPerMinute": 0}),
    ] {
        assert_eq!(s.call(&s.admin, "PATCH", "/v1/settings", bad).status, 400);
    }
    s.stop();
}

/// Saving settings used to write the running configuration: a `--host` given once became
/// permanent, and a relative dataDir was resolved twice and no longer found.
#[test]
fn saving_settings_changes_nothing_else_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("easydb.json");
    std::fs::write(&file, r#"{"dataDir": "data", "host": "localhost"}"#).unwrap();
    let r = start_with(dir, |c| c.config_path = Some(file.clone()));
    r.ok(
        "PATCH",
        "/v1/settings",
        json!({ "rateLimitPerMinute": 500 }),
    );
    let saved: Json = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved["rateLimitPerMinute"], 500);
    assert_eq!(saved["dataDir"], "data");
    assert_eq!(saved["host"], "localhost");
    assert_eq!(saved["apiPort"], 8081);
    assert_eq!(
        r.ok("GET", "/v1/settings", Json::Null)["rateLimitPerMinute"],
        500
    );
    // A file that was broken by hand meanwhile is reported and left alone.
    std::fs::write(&file, "{oops").unwrap();
    let res = r.call(
        &r.admin,
        "PATCH",
        "/v1/settings",
        json!({ "rateLimitPerMinute": 600 }),
    );
    assert_eq!(res.status, 400);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{oops");
    assert_eq!(
        r.ok("GET", "/v1/settings", Json::Null)["rateLimitPerMinute"],
        500
    );
    r.stop();
}

#[test]
fn permissions_need_real_collection_names() {
    let r = start();
    for name in ["a.b", "$x", "", "two words", "x/y"] {
        let body = json!({ "name": "k", "permissions": { name: ["read"] } });
        let res = r.call(&r.admin, "POST", "/v1/keys", body);
        assert_eq!(
            (res.status, res.code().as_str()),
            (400, "BAD_REQUEST"),
            "{name}"
        );
    }
    r.key(json!({ "*": ["read"], "blog-posts": ["create"] }));
    r.stop();
}

#[test]
fn a_key_without_read_access_does_not_learn_how_many_records_exist() {
    let r = start();
    r.ok("POST", "/v1/query", json!({ "query": "add lead with n 1" }));
    let website = r.key(json!({ "leads": ["create"] }));
    for path in ["/v1/collections", "/v1/collections/leads"] {
        let j = r.call(&website, "GET", path, Json::Null).json().to_string();
        assert!(
            j.contains("leads") && !j.contains("\"records\""),
            "{path}: {j}"
        );
    }
    let reader = r.key(json!({ "leads": ["read"] }));
    assert_eq!(
        r.call(&reader, "GET", "/v1/collections/leads", Json::Null)
            .json()["records"],
        1
    );
    r.stop();
}

/// `localhost` can mean ::1, where another user of this machine could be listening for the token.
#[test]
fn addresses_name_the_exact_interface() {
    let r = start();
    let info = std::fs::read_to_string(r.dir.path().join("data/server.json")).unwrap();
    let info: Json = serde_json::from_str(&info).unwrap();
    for k in ["api", "dashboard"] {
        assert!(
            info[k].as_str().unwrap().starts_with("http://127.0.0.1:"),
            "{info}"
        );
    }
    r.stop();
}

#[cfg(unix)]
#[test]
fn files_are_private_and_long_paths_are_not_kept() {
    use std::os::unix::fs::PermissionsExt;
    let r = start();
    let up = r.ok("POST", "/v1/backups/upload", json!("not a backup"));
    let name = up["name"].as_str().unwrap();
    let file = r.dir.path().join("data/backups").join(name);
    assert_eq!(
        std::fs::metadata(file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    r.ok("POST", "/v1/backups", Json::Null);
    let data = r.dir.path().join("data");
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&data), 0o700);
    for f in ["data.edb", "wal.log", "server.json", "system/data.edb"] {
        assert_eq!(mode(&data.join(f)), 0o600, "{f}");
    }
    for f in std::fs::read_dir(data.join("backups")).unwrap() {
        assert_eq!(mode(&f.unwrap().path()), 0o600);
    }
    let res = r.call(
        &r.admin,
        "POST",
        &format!("/v1/backups/{name}/restore"),
        Json::Null,
    );
    assert_eq!((res.status, res.code().as_str()), (400, "BAD_BACKUP"));

    r.call(
        "wrong",
        "GET",
        &format!("/v1/{}", "x".repeat(5000)),
        Json::Null,
    );
    let activity = r.ok("GET", "/v1/activity", Json::Null);
    let longest = activity["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["path"].as_str().unwrap().len());
    assert!(longest.max().unwrap() <= 210);
    r.stop();
}
