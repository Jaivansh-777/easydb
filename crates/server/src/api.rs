//! The HTTP API. Every route checks the caller's permissions here, on the server.

use crate::App;
use crate::auth::{Action, Principal, parse_permissions};
use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequest, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use axum::{Extension, Json as Reply, Router};
use easydb_engine::query::json as structured;
use easydb_engine::query::parser::Params;
use easydb_engine::*;
use futures_util::StreamExt;
use serde_json::{Value as Json, json};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;
use tokio::io::AsyncWriteExt;

const MAX_BATCH: usize = 1000;
const MAX_UPLOAD: u64 = 4 << 30;

#[derive(Debug)]
pub struct ApiError {
    status: u16,
    code: &'static str,
    message: String,
    hint: Option<String>,
    span: Option<(usize, usize)>,
    pub retry_after: Option<u64>,
}

impl ApiError {
    pub fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        ApiError {
            status,
            code,
            message: message.into(),
            hint: None,
            span: None,
            retry_after: None,
        }
    }
    pub fn hint(mut self, h: impl Into<String>) -> Self {
        self.hint = Some(h.into());
        self
    }
}

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        use ErrorCode::*;
        let status = match e.code {
            BadRequest | Query | Validation => 400,
            RecordNotFound | CollectionNotFound => 404,
            Unique | CollectionExists => 409,
            TooLarge => 413,
            Timeout => 408,
            Locked | WritesStopped => 503,
            Corrupt | Io => 500,
        };
        let mut out = ApiError {
            status,
            code: e.code.as_str(),
            message: e.message,
            hint: e.hint,
            span: e.span,
            retry_after: None,
        };
        if status == 500 {
            // Details such as file paths stay in the server log.
            eprintln!("easydb: {}: {}", out.code, out.message);
            out.message = "The database had an internal problem".into();
            out.hint = Some("See the EasyDB server log for details".into());
        }
        out
    }
}

/// Carried to the middleware so failures show up in the activity list.
#[derive(Clone)]
struct Failure(String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut error = json!({ "code": self.code, "message": self.message });
        if let Some(h) = self.hint {
            error["hint"] = json!(h);
        }
        if let Some((at, len)) = self.span {
            error["position"] = json!({ "start": at, "length": len });
        }
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut r = (status, Reply(json!({ "error": error }))).into_response();
        if let Some(s) = self.retry_after {
            r.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(s));
        }
        r.extensions_mut().insert(Failure(self.message));
        r
    }
}

type Out = Result<Reply<Json>, ApiError>;
type Ctx = State<Arc<App>>;
type Who = Extension<Principal>;

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::new(400, "BAD_REQUEST", m)
}

/// A JSON body with friendly errors.
struct Input(Json);

impl<S: Send + Sync> FromRequest<S> for Input {
    type Rejection = ApiError;
    async fn from_request(req: Request, s: &S) -> Result<Self, ApiError> {
        let b = Bytes::from_request(req, s).await.map_err(|e| {
            if e.into_response().status() == StatusCode::PAYLOAD_TOO_LARGE {
                ApiError::new(413, "TOO_LARGE", "The request is too large")
                    .hint("Send fewer records at once")
            } else {
                bad("The request body could not be read")
            }
        })?;
        if b.is_empty() {
            return Ok(Input(json!({})));
        }
        serde_json::from_slice(&b)
            .map(Input)
            .map_err(|e| bad(format!("The request body is not valid JSON: {e}")))
    }
}

/// Database work waits on the disk, so it runs away from the network threads.
async fn run<T: Send + 'static>(
    app: &Arc<App>,
    f: impl FnOnce(&App) -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || f(&app))
        .await
        .map_err(|e| {
            eprintln!("easydb: a request crashed: {e}");
            ApiError::new(500, "INTERNAL", "The database had an internal problem")
        })?
}

fn records(v: &[Value]) -> Json {
    v.iter().map(Value::to_json).collect()
}

/// A key without read access learns nothing about stored data from its writes.
fn outcome(o: Outcome, can_read: bool) -> Json {
    match o {
        Outcome::Records(r) => {
            json!({ "kind": "records", "records": records(&r.records), "hasMore": r.has_more, "plan": r.plan, "scanned": r.scanned })
        }
        Outcome::Count(n) => json!({ "kind": "count", "count": n }),
        Outcome::Added(r) => json!({ "kind": "added", "count": r.len(), "records": records(&r) }),
        Outcome::Updated(r) if can_read => {
            json!({ "kind": "updated", "count": r.len(), "records": records(&r) })
        }
        Outcome::Updated(r) => {
            json!({ "kind": "updated", "count": r.len(), "records": r.iter().map(|r| json!({"id": r.get("id").map(Value::to_json)})).collect::<Vec<_>>() })
        }
        Outcome::Deleted(ids) => json!({ "kind": "deleted", "count": ids.len(), "ids": ids }),
    }
}

fn authorize(who: &Principal, s: &Statement) -> Result<(), ApiError> {
    let c = s.collection();
    who.need(
        c,
        match s {
            Statement::Get(_) | Statement::Count { .. } => Action::Read,
            Statement::Add { .. } => Action::Create,
            Statement::Update { .. } => Action::Update,
            Statement::Delete { .. } => Action::Delete,
        },
    )?;
    // Which records a filter matches reveals what they contain.
    if s.is_write() && s.filter().is_some_and(|f| f.exact_id().is_none()) {
        who.need(c, Action::Read)?;
    }
    Ok(())
}

/// Collection names are only suggested to admins.
fn hide_names<T>(who: &Principal, r: Result<T>) -> Result<T, ApiError> {
    r.map_err(|mut e| {
        if e.code == ErrorCode::CollectionNotFound && !who.admin {
            e.hint = None;
        }
        e.into()
    })
}

fn perform(app: &App, who: &Principal, s: &Statement) -> Result<Json, ApiError> {
    authorize(who, s)?;
    let start = Instant::now();
    let mut j = outcome(
        hide_names(who, app.db.execute(s))?,
        who.can(s.collection(), Action::Read),
    );
    j["ms"] = json!(ms(start));
    Ok(j)
}

fn ms(start: Instant) -> f64 {
    (start.elapsed().as_secs_f64() * 1e5).round() / 100.0
}

// ---------------------------------------------------------------- collections

/// The schema helps a form that only adds records; how many records exist does not.
fn described(who: &Principal, c: &CollectionInfo) -> Json {
    let mut j = c.to_json();
    if !who.can(&c.name, Action::Read)
        && let Some(o) = j.as_object_mut()
    {
        o.shift_remove("records");
    }
    j
}

async fn list_collections(State(app): Ctx, Extension(who): Who) -> Out {
    let list = run(&app, |a| Ok(a.db.collections()?)).await?;
    Ok(Reply(
        json!({ "collections": list.iter().filter(|c| who.sees(&c.name)).map(|c| described(&who, c)).collect::<Vec<_>>() }),
    ))
}

async fn create_collection(State(app): Ctx, Extension(who): Who, Input(j): Input) -> Out {
    who.need_admin()?;
    run(&app, move |a| {
        let c = a.db.create_collection(&CollectionDef::from_json(&j)?)?;
        a.auth
            .audit(&who.name, &format!("Created collection {}", c.name))?;
        Ok(Reply(c.to_json()))
    })
    .await
}

async fn get_collection(State(app): Ctx, Extension(who): Who, Path(c): Path<String>) -> Out {
    if !who.sees(&c) {
        who.need(&c, Action::Read)?;
    }
    run(&app, move |a| {
        let c = hide_names(&who, a.db.collection(&c))?;
        Ok(Reply(described(&who, &c)))
    })
    .await
}

async fn patch_collection(
    State(app): Ctx,
    Extension(who): Who,
    Path(c): Path<String>,
    Input(j): Input,
) -> Out {
    who.need_admin()?;
    let strict = j
        .get("strict")
        .and_then(Json::as_bool)
        .ok_or_else(|| bad("Send {\"strict\": true} or {\"strict\": false}"))?;
    run(&app, move |a| {
        let info = a.db.set_strict(&c, strict)?;
        a.auth.audit(
            &who.name,
            &format!(
                "Turned strict mode {} for {c}",
                if strict { "on" } else { "off" }
            ),
        )?;
        Ok(Reply(info.to_json()))
    })
    .await
}

async fn drop_collection(State(app): Ctx, Extension(who): Who, Path(c): Path<String>) -> Out {
    who.need_admin()?;
    run(&app, move |a| {
        a.db.drop_collection(&c)?;
        a.auth
            .audit(&who.name, &format!("Deleted collection {c}"))?;
        Ok(Reply(json!({ "deleted": c })))
    })
    .await
}

async fn put_field(
    State(app): Ctx,
    Extension(who): Who,
    Path((c, f)): Path<(String, String)>,
    Input(mut j): Input,
) -> Out {
    who.need_admin()?;
    if let Some(o) = j.as_object_mut() {
        o.insert("name".into(), json!(f));
    }
    run(&app, move |a| {
        let info = a.db.set_field(&c, &FieldDef::from_json(&j)?)?;
        a.auth.audit(&who.name, &format!("Changed field {c}.{f}"))?;
        Ok(Reply(info.to_json()))
    })
    .await
}

async fn remove_field(
    State(app): Ctx,
    Extension(who): Who,
    Path((c, f)): Path<(String, String)>,
) -> Out {
    who.need_admin()?;
    run(&app, move |a| {
        let info = a.db.remove_field(&c, &f)?;
        a.auth
            .audit(&who.name, &format!("Removed field {c}.{f} from the schema"))?;
        Ok(Reply(info.to_json()))
    })
    .await
}

// ---------------------------------------------------------------- records

/// One object adds one record. A list adds all of them or none.
async fn add_records(
    State(app): Ctx,
    Extension(who): Who,
    Path(c): Path<String>,
    Input(j): Input,
) -> Out {
    let many = j.is_array();
    let list = match j {
        Json::Array(a) if a.is_empty() || a.len() > MAX_BATCH => {
            return Err(bad(format!(
                "Add between 1 and {MAX_BATCH} records at once"
            )));
        }
        Json::Array(a) => a,
        one => vec![one],
    };
    run(&app, move |a| {
        let records = list.iter().map(Value::from_json).collect::<Result<_>>()?;
        let mut out = perform(
            a,
            &who,
            &Statement::Add {
                collection: c,
                records,
            },
        )?;
        Ok(Reply(if many { out } else { out["records"][0].take() }))
    })
    .await
}

async fn get_record(
    State(app): Ctx,
    Extension(who): Who,
    Path((c, id)): Path<(String, String)>,
) -> Out {
    run(&app, move |a| {
        let q = GetQuery {
            collection: c,
            filter: Some(Expr::by_id(&id)),
            ..Default::default()
        };
        let mut out = perform(a, &who, &Statement::Get(q))?;
        one(&mut out["records"], &id)
    })
    .await
}

fn one(list: &mut Json, id: &str) -> Out {
    match list.get_mut(0) {
        Some(r) => Ok(Reply(r.take())),
        None => Err(ApiError::new(
            404,
            "RECORD_NOT_FOUND",
            format!("There is no record with id \"{id}\""),
        )),
    }
}

async fn update_record(
    State(app): Ctx,
    Extension(who): Who,
    Path((c, id)): Path<(String, String)>,
    Input(j): Input,
) -> Out {
    let (set, unset) = changes(&j)?;
    run(&app, move |a| {
        let mut out = perform(
            a,
            &who,
            &Statement::Update {
                collection: c,
                filter: Some(Expr::by_id(&id)),
                set,
                unset,
            },
        )?;
        one(&mut out["records"], &id)
    })
    .await
}

fn changes(j: &Json) -> Result<structured::Changes, ApiError> {
    Ok(structured::patch(j.get("set"), j.get("unset"))?)
}

async fn delete_record(
    State(app): Ctx,
    Extension(who): Who,
    Path((c, id)): Path<(String, String)>,
) -> Out {
    run(&app, move |a| {
        let mut out = perform(
            a,
            &who,
            &Statement::Delete {
                collection: c,
                filter: Some(Expr::by_id(&id)),
            },
        )?;
        let _ = one(&mut out["ids"], &id)?;
        Ok(Reply(json!({ "deleted": id })))
    })
    .await
}

// ---------------------------------------------------------------- queries

async fn query_records(
    State(app): Ctx,
    Extension(who): Who,
    Path(c): Path<String>,
    Input(mut j): Input,
) -> Out {
    // `typedDates` marks dates as {"$date": ...}, for editors that must not confuse them with text.
    let typed = j.as_object_mut().and_then(|o| o.remove("typedDates")) == Some(json!(true));
    let q = structured::get(&c, &j)?;
    run(&app, move |a| {
        who.need(&q.collection, Action::Read)?;
        let start = Instant::now();
        let r = hide_names(&who, a.db.get(&q))?;
        let records: Json = r.records.iter().map(|v| if typed { v.to_typed_json() } else { v.to_json() }).collect();
        Ok(Reply(json!({ "kind": "records", "records": records, "hasMore": r.has_more, "plan": r.plan, "scanned": r.scanned, "ms": ms(start) })))
    })
    .await
}

async fn count_records(
    State(app): Ctx,
    Extension(who): Who,
    Path(c): Path<String>,
    Input(j): Input,
) -> Out {
    let filter = structured::filter(j.get("where").unwrap_or(&Json::Null))?;
    run(&app, move |a| {
        perform(
            a,
            &who,
            &Statement::Count {
                collection: c,
                filter,
            },
        )
        .map(Reply)
    })
    .await
}

async fn change_where(app: Arc<App>, who: Principal, op: &str, c: String, mut j: Json) -> Out {
    let o = j.as_object_mut().ok_or_else(|| bad("Send an object"))?;
    o.insert("op".into(), json!(op));
    o.insert("collection".into(), json!(c));
    let s = structured::operation(&j)?;
    run(&app, move |a| perform(a, &who, &s).map(Reply)).await
}

async fn update_where(
    State(app): Ctx,
    Extension(who): Who,
    Path(c): Path<String>,
    Input(j): Input,
) -> Out {
    change_where(app, who, "update", c, j).await
}

async fn delete_where(
    State(app): Ctx,
    Extension(who): Who,
    Path(c): Path<String>,
    Input(j): Input,
) -> Out {
    change_where(app, who, "delete", c, j).await
}

async fn batch(State(app): Ctx, Extension(who): Who, Input(j): Input) -> Out {
    let ops = j
        .get("operations")
        .and_then(Json::as_array)
        .ok_or_else(|| bad("Send {\"operations\": [...]}"))?;
    if ops.is_empty() || ops.len() > MAX_BATCH {
        return Err(bad(format!(
            "A batch needs between 1 and {MAX_BATCH} operations"
        )));
    }
    let steps = ops
        .iter()
        .enumerate()
        .map(|(i, o)| structured::operation(o).map_err(|e| step_error(i, e)))
        .collect::<Result<Vec<_>, _>>()?;
    run(&app, move |a| {
        steps.iter().try_for_each(|s| authorize(&who, s))?;
        let done = a.db.transaction(|t| {
            steps
                .iter()
                .enumerate()
                .map(|(i, s)| t.execute(s).map_err(|e| step_error(i, e)))
                .collect::<Result<Vec<_>>>()
        });
        let results = hide_names(&who, done)?
            .into_iter()
            .zip(&steps)
            .map(|(o, s)| outcome(o, who.can(s.collection(), Action::Read)));
        Ok(Reply(json!({ "results": results.collect::<Vec<_>>() })))
    })
    .await
}

fn step_error(i: usize, mut e: Error) -> Error {
    e.message = format!(
        "Operation {} failed, so nothing was changed: {}",
        i + 1,
        e.message
    );
    e
}

async fn easy_query(State(app): Ctx, Extension(who): Who, Input(j): Input) -> Out {
    let text = j
        .get("query")
        .and_then(Json::as_str)
        .ok_or_else(|| bad("Send {\"query\": \"show all customers\"}"))?
        .to_string();
    let params: Params = match j.get("params") {
        None | Some(Json::Null) => Params::new(),
        Some(Json::Object(o)) => o
            .iter()
            .map(|(k, v)| Ok((k.clone(), Value::from_json(v)?)))
            .collect::<Result<_>>()?,
        Some(_) => return Err(bad("params must be an object")),
    };
    run(&app, move |a| {
        let s = a.db.prepare(&text, &params)?;
        if !(who.admin && s.is_write()) {
            return perform(a, &who, &s).map(Reply);
        }
        // Only an admin may create a collection by adding to it.
        let start = Instant::now();
        let mut j = outcome(a.db.transaction(|t| t.execute_creating(&s))?, true);
        j["ms"] = json!(ms(start));
        Ok(Reply(j))
    })
    .await
}

// ---------------------------------------------------------------- administration

async fn status(State(app): Ctx, Extension(who): Who) -> Out {
    let basic = json!({ "status": "running", "version": env!("CARGO_PKG_VERSION") });
    if !who.admin {
        return Ok(Reply(basic));
    }
    run(&app, move |a| {
        let s = a.db.stats()?;
        let mut j = basic;
        j["uptimeSeconds"] = json!(a.started.elapsed().as_secs());
        j["collections"] = json!(s.collections);
        j["records"] = json!(s.records);
        j["dataBytes"] = json!(s.data_bytes);
        j["freeBytes"] = json!(s.free_bytes);
        j["walBytes"] = json!(s.wal_bytes);
        j["commits"] = json!(s.commits);
        j["checkpoints"] = json!(s.checkpoints);
        j["recoveredCommits"] = json!(s.recovered);
        j["writesStopped"] = json!(s.writes_stopped);
        j["requests"] = json!(a.activity.total());
        j["keys"] = json!(a.auth.count());
        j["name"] = json!(a.name());
        j["dataDir"] = json!(a.db.dir().display().to_string());
        Ok(Reply(j))
    })
    .await
}

async fn list_keys(State(app): Ctx, Extension(who): Who) -> Out {
    who.need_admin()?;
    Ok(Reply(json!({ "keys": app.auth.list() })))
}

async fn create_key(State(app): Ctx, Extension(who): Who, Input(j): Input) -> Out {
    who.need_admin()?;
    let name = j
        .get("name")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    let admin = j.get("admin").and_then(Json::as_bool).unwrap_or(false);
    let permissions = j
        .get("permissions")
        .map_or(Ok(Default::default()), parse_permissions)?;
    run(&app, move |a| {
        let (secret, mut key) = a.auth.create(&name, admin, permissions)?;
        a.auth.audit(
            &who.name,
            &format!(
                "Created {}API key \"{}\"",
                if admin { "admin " } else { "" },
                name.trim()
            ),
        )?;
        key["secret"] = json!(secret);
        Ok(Reply(key))
    })
    .await
}

async fn patch_key(
    State(app): Ctx,
    Extension(who): Who,
    Path(id): Path<String>,
    Input(j): Input,
) -> Out {
    who.need_admin()?;
    let p = parse_permissions(j.get("permissions").unwrap_or(&Json::Null))?;
    run(&app, move |a| {
        let key = a.auth.set_permissions(&id, p)?;
        a.auth.audit(
            &who.name,
            &format!("Changed permissions of API key {}", key["name"]),
        )?;
        Ok(Reply(key))
    })
    .await
}

async fn revoke_key(State(app): Ctx, Extension(who): Who, Path(id): Path<String>) -> Out {
    who.need_admin()?;
    run(&app, move |a| {
        let name = a.auth.revoke(&id)?;
        a.auth
            .audit(&who.name, &format!("Revoked API key \"{name}\""))?;
        Ok(Reply(json!({ "revoked": id })))
    })
    .await
}

async fn activity(State(app): Ctx, Extension(who): Who) -> Out {
    who.need_admin()?;
    run(&app, |a| {
        Ok(Reply(
            json!({ "requests": a.activity.list(), "events": a.auth.events()? }),
        ))
    })
    .await
}

async fn check(State(app): Ctx, Extension(who): Who) -> Out {
    who.need_admin()?;
    run(&app, |a| {
        let start = Instant::now();
        match a.db.check() {
            Ok(r) => Ok(Reply(json!({ "ok": true, "collections": r.collections, "records": r.records, "indexEntries": r.index_entries,
                "pages": r.pages, "freePages": r.free_pages, "ms": ms(start) }))),
            // An admin asked for exactly this detail.
            Err(e) => Ok(Reply(json!({ "ok": false, "problem": e.message, "ms": ms(start) }))),
        }
    })
    .await
}

async fn get_settings(State(app): Ctx, Extension(who): Who) -> Out {
    who.need_admin()?;
    Ok(Reply(json!(*app.config.read())))
}

/// These settings take effect at once and are saved to easydb.json.
async fn patch_settings(State(app): Ctx, Extension(who): Who, Input(j): Input) -> Out {
    who.need_admin()?;
    let o = j.as_object().ok_or_else(|| bad("Send an object"))?;
    if let Some(k) = o
        .keys()
        .find(|k| !["allowedOrigins", "rateLimitPerMinute"].contains(&k.as_str()))
    {
        return Err(
            bad(format!("'{k}' cannot be changed while EasyDB is running"))
                .hint("Edit easydb.json, then restart EasyDB"),
        );
    }
    let mut merged = json!(*app.config.read());
    o.iter().for_each(|(k, v)| merged[k] = v.clone());
    let next: crate::Config = serde_json::from_value(merged).map_err(|e| bad(e.to_string()))?;
    next.validate()?;
    run(&app, move |a| {
        let mut c = a.config.write();
        if let Some(path) = &a.config_path {
            // The running settings may differ from the file: --host, and a resolved dataDir.
            let mut file = crate::Config::load(path)?;
            file.allowed_origins = next.allowed_origins.clone();
            file.rate_limit_per_minute = next.rate_limit_per_minute;
            file.save(path)?;
        }
        *c = next;
        a.auth.audit(&who.name, "Changed settings")?;
        Ok(Reply(json!(*c)))
    })
    .await
}

async fn shutdown(State(app): Ctx, Extension(who): Who) -> Out {
    if who.id != "local" {
        return Err(ApiError::new(
            403,
            "FORBIDDEN",
            "Only the easydb command on this machine can stop the server",
        ));
    }
    app.stop.notify_one();
    Ok(Reply(json!({ "stopping": true })))
}

// ---------------------------------------------------------------- backups

/// Only names we generate are accepted, so a name can never point outside the backup folder.
fn backup_path(app: &App, name: &str) -> Result<std::path::PathBuf, ApiError> {
    let stem = name.strip_suffix(".easydb").unwrap_or("");
    if stem.is_empty() || !stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(bad("That is not a backup name"));
    }
    Ok(app.db.dir().join("backups").join(name))
}

fn new_backup(app: &App, label: &str) -> Result<(String, std::path::PathBuf), ApiError> {
    let now = value::format_date(value::now_ms());
    let name = format!("{label}-{}.easydb", now[..23].replace([':', '.'], "-"));
    let path = backup_path(app, &name)?;
    std::fs::create_dir_all(path.parent().expect("has a folder")).map_err(Error::from)?;
    Ok((name, path))
}

fn backup_json(name: &str, path: &std::path::Path) -> Result<Json, ApiError> {
    let m = std::fs::metadata(path)
        .map_err(|_| ApiError::new(404, "BACKUP_NOT_FOUND", "There is no backup with that name"))?;
    let at = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| Value::Date(d.as_millis() as i64).to_json());
    Ok(json!({ "name": name, "bytes": m.len(), "createdAt": at }))
}

async fn list_backups(State(app): Ctx, Extension(who): Who) -> Out {
    who.need_admin()?;
    run(&app, |a| {
        let mut out = vec![];
        for e in std::fs::read_dir(a.db.dir().join("backups"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".easydb") {
                out.push(backup_json(&name, &e.path())?);
            }
        }
        out.sort_by(|a, b| b["createdAt"].as_str().cmp(&a["createdAt"].as_str()));
        Ok(Reply(json!({ "backups": out })))
    })
    .await
}

async fn create_backup(State(app): Ctx, Extension(who): Who) -> Out {
    who.need_admin()?;
    run(&app, move |a| {
        let (name, path) = new_backup(a, "backup")?;
        a.db.backup(&path)?;
        a.auth.audit(&who.name, &format!("Created backup {name}"))?;
        Ok(Reply(backup_json(&name, &path)?))
    })
    .await
}

async fn download_backup(
    State(app): Ctx,
    Extension(who): Who,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    who.need_admin()?;
    let path = backup_path(&app, &name)?;
    let f = tokio::fs::File::open(path)
        .await
        .map_err(|_| ApiError::new(404, "BACKUP_NOT_FOUND", "There is no backup with that name"))?;
    let len = f.metadata().await.map_err(Error::from)?.len();
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream".to_string()),
        (header::CONTENT_LENGTH, len.to_string()),
        (
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{name}\""),
        ),
    ];
    Ok((
        headers,
        Body::from_stream(tokio_util::io::ReaderStream::new(f)),
    )
        .into_response())
}

async fn delete_backup(State(app): Ctx, Extension(who): Who, Path(name): Path<String>) -> Out {
    who.need_admin()?;
    run(&app, move |a| {
        let path = backup_path(a, &name)?;
        backup_json(&name, &path)?;
        std::fs::remove_file(path).map_err(Error::from)?;
        a.auth.audit(&who.name, &format!("Deleted backup {name}"))?;
        Ok(Reply(json!({ "deleted": name })))
    })
    .await
}

/// Stores an uploaded backup file. It is only checked and used by a later restore.
async fn upload_backup(State(app): Ctx, Extension(who): Who, body: Body) -> Out {
    who.need_admin()?;
    let (name, path) = new_backup(&app, "uploaded")?;
    let tmp = path.with_extension("part");
    let save = async {
        let mut o = private_file();
        o.create_new(true);
        let f = tokio::fs::OpenOptions::from(o).open(&tmp).await;
        let mut f = f.map_err(Error::from)?;
        let (mut stream, mut total) = (body.into_data_stream(), 0u64);
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| bad("The upload was interrupted"))?;
            total += chunk.len() as u64;
            if total > MAX_UPLOAD {
                return Err(ApiError::new(
                    413,
                    "TOO_LARGE",
                    "The backup file is too large",
                ));
            }
            f.write_all(&chunk).await.map_err(Error::from)?;
        }
        f.sync_all().await.map_err(Error::from)?;
        tokio::fs::rename(&tmp, &path).await.map_err(Error::from)?;
        backup_json(&name, &path)
    };
    let result = save.await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    result.map(Reply)
}

/// Keeps a copy of the current data before replacing it.
async fn restore_backup(State(app): Ctx, Extension(who): Who, Path(name): Path<String>) -> Out {
    who.need_admin()?;
    run(&app, move |a| {
        let path = backup_path(a, &name)?;
        backup_json(&name, &path)?;
        let (safety, safety_path) = new_backup(a, "before-restore")?;
        a.db.backup(&safety_path)?;
        let report = a.db.restore(&path).map_err(|e| {
            let _ = std::fs::remove_file(&safety_path);
            // A damaged backup is the caller's file, not a problem with this database.
            if e.code == ErrorCode::Corrupt { ApiError::new(400, "BAD_BACKUP", e.message).hint("Nothing was changed") } else { e.into() }
        })?;
        a.auth.audit(&who.name, &format!("Restored backup {name}"))?;
        Ok(Reply(json!({ "restored": name, "previousDataSavedAs": safety, "collections": report.collections, "records": report.records })))
    })
    .await
}

// ---------------------------------------------------------------- sessions and middleware

fn cookie<'a>(app: &App, h: &'a HeaderMap) -> Option<&'a str> {
    let all = h
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok());
    all.flat_map(|v| v.split(';')).find_map(|c| {
        c.trim()
            .strip_prefix(app.cookie.as_str())?
            .strip_prefix('=')
    })
}

fn set_cookie(
    app: &App,
    h: &HeaderMap,
    token: &str,
    age: u32,
) -> [(header::HeaderName, String); 1] {
    let secure = if h.get("x-forwarded-proto").is_some_and(|v| v == "https") {
        "; Secure"
    } else {
        ""
    };
    [(
        header::SET_COOKIE,
        format!(
            "{}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}{secure}",
            app.cookie
        ),
    )]
}

fn peer(req: &Request) -> String {
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or("local".into(), |c| c.0.ip().to_string())
}

/// Browsers cannot add this header to a request from another site without our permission,
/// which is never given. It stops other pages from using the dashboard's cookie.
fn from_dashboard(h: &HeaderMap) -> Result<(), ApiError> {
    if h.get("x-easydb-dashboard").is_some_and(|v| v == "1") {
        Ok(())
    } else {
        Err(
            ApiError::new(403, "FORBIDDEN", "This address only serves the dashboard")
                .hint("Use the API port with an API key"),
        )
    }
}

async fn login_code(State(app): Ctx, Extension(who): Who) -> Out {
    Ok(Reply(json!({ "code": app.auth.login_code(&who)? })))
}

async fn sign_in(State(app): Ctx, req: Request) -> Result<Response, ApiError> {
    from_dashboard(req.headers())?;
    let (from, headers) = (peer(&req), req.headers().clone());
    let Input(j) = Input::from_request(req, &()).await?;
    let limit = app.config.read().rate_limit_per_minute;
    let text = |k: &str| j.get(k).and_then(Json::as_str).map(str::trim);
    let token = match text("code") {
        Some(code) => app.auth.session_from_code(code, &from)?,
        None => app
            .auth
            .start_session(text("key").unwrap_or(""), &from, limit)?,
    };
    Ok((
        set_cookie(&app, &headers, &token, 12 * 3600),
        Reply(json!({ "signedIn": true })),
    )
        .into_response())
}

async fn sign_out(State(app): Ctx, headers: HeaderMap) -> Result<Response, ApiError> {
    from_dashboard(&headers)?;
    if let Some(t) = cookie(&app, &headers) {
        app.auth.end_session(t);
    }
    Ok((
        set_cookie(&app, &headers, "", 0),
        Reply(json!({ "signedIn": false })),
    )
        .into_response())
}

fn identify(app: &App, req: &Request, dashboard: bool) -> Result<Principal, ApiError> {
    let h = req.headers();
    let limit = app.config.read().rate_limit_per_minute;
    if dashboard {
        from_dashboard(h)?;
        return app.auth.session(cookie(app, h).unwrap_or(""), limit);
    }
    let key = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let key = key.ok_or_else(|| {
        ApiError::new(401, "UNAUTHORIZED", "An API key is needed")
            .hint("Send the header: Authorization: Bearer <your key>")
    })?;
    let p = app.auth.check_key(key.trim(), &peer(req), limit)?;
    if p.admin && h.contains_key(header::ORIGIN) {
        return Err(ApiError::new(
            403,
            "ADMIN_KEY_IN_BROWSER",
            "Admin keys are refused when they come from a web page",
        )
        .hint("Anyone can read a key inside a page. Call EasyDB from your own server instead"));
    }
    Ok(p)
}

async fn guard(
    State((app, dashboard)): State<(Arc<App>, bool)>,
    mut req: Request,
    next: Next,
) -> Response {
    let (start, method, path) = (
        Instant::now(),
        req.method().clone(),
        format!("/v1{}", req.uri().path()),
    );
    let origin = req.headers().get(header::ORIGIN).cloned();
    let allowed = origin.filter(|o| {
        !dashboard
            && app
                .config
                .read()
                .allowed_origins
                .iter()
                .any(|a| o == a.as_str())
    });

    let mut who = None;
    let mut res = if method == Method::OPTIONS && !dashboard {
        StatusCode::NO_CONTENT.into_response()
    } else {
        match identify(&app, &req, dashboard) {
            Err(e) => e.into_response(),
            Ok(p) => {
                who = Some(p.clone());
                req.extensions_mut().insert(p);
                next.run(req).await
            }
        }
    };
    let failure = res.extensions().get::<Failure>().map(|f| f.0.clone());
    // The dashboard refreshing itself is not interesting; everything else is.
    let quiet = method == Method::OPTIONS
        || (method == Method::GET && dashboard && failure.is_none())
        || path == "/v1/status";
    if !quiet {
        let source = who.as_ref().map_or("Unknown key", |p| {
            if p.dashboard { "Dashboard" } else { &p.name }
        });
        // Anyone who reaches the port can cause an entry, so its size is limited.
        let path: String = path.chars().take(200).collect();
        app.activity.add(json!({
            "at": Value::Date(value::now_ms()).to_json(), "who": source, "method": method.as_str(), "path": path,
            "status": res.status().as_u16(), "ms": ms(start), "error": failure,
        }));
    }
    let h = res.headers_mut();
    if let Some(o) = allowed {
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, o);
        h.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, PATCH, PUT, DELETE"),
        );
        h.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("authorization, content-type"),
        );
        h.insert(
            header::ACCESS_CONTROL_MAX_AGE,
            HeaderValue::from_static("600"),
        );
    }
    h.insert(header::VARY, HeaderValue::from_static("Origin"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

async fn safe_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    res
}

async fn not_found() -> ApiError {
    ApiError::new(404, "NOT_FOUND", "There is nothing at this address")
        .hint("The API starts at /v1")
}

pub fn router(app: Arc<App>, dashboard: bool) -> Router {
    let body = app.config.read().max_body_mb << 20;
    let v1 = Router::new()
        .route("/status", get(status))
        .route("/query", post(easy_query))
        .route("/batch", post(batch))
        .route(
            "/collections",
            get(list_collections).post(create_collection),
        )
        .route(
            "/collections/{c}",
            get(get_collection)
                .patch(patch_collection)
                .delete(drop_collection),
        )
        .route(
            "/collections/{c}/fields/{f}",
            put(put_field).delete(remove_field),
        )
        .route("/collections/{c}/records", post(add_records))
        .route(
            "/collections/{c}/records/{id}",
            get(get_record).patch(update_record).delete(delete_record),
        )
        .route("/collections/{c}/query", post(query_records))
        .route("/collections/{c}/count", post(count_records))
        .route("/collections/{c}/update", post(update_where))
        .route("/collections/{c}/delete", post(delete_where))
        .route("/keys", get(list_keys).post(create_key))
        .route("/keys/{id}", patch(patch_key).delete(revoke_key))
        .route("/login-code", post(login_code))
        .route("/activity", get(activity))
        .route("/check", post(check))
        .route("/settings", get(get_settings).patch(patch_settings))
        .route("/backups", get(list_backups).post(create_backup))
        .route(
            "/backups/upload",
            post(upload_backup).layer(DefaultBodyLimit::disable()),
        )
        .route(
            "/backups/{name}",
            get(download_backup).delete(delete_backup),
        )
        .route("/backups/{name}/restore", post(restore_backup))
        .route("/shutdown", post(shutdown))
        .fallback(not_found)
        .method_not_allowed_fallback(|| async {
            ApiError::new(
                405,
                "METHOD_NOT_ALLOWED",
                "This address does not support that method",
            )
        })
        .layer(middleware::from_fn_with_state(
            (app.clone(), dashboard),
            guard,
        ));
    let mut r = Router::new().nest("/v1", v1).route(
        "/health",
        get(|| async { Reply(json!({ "status": "ok" })) }),
    );
    r = if dashboard {
        r.route("/session", post(sign_in).delete(sign_out))
            .fallback(crate::web::serve)
    } else {
        r.fallback(not_found)
    };
    r.layer(DefaultBodyLimit::max(body))
        .layer(middleware::from_fn(safe_headers))
        .with_state(app)
}
