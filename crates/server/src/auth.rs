//! API keys, permissions, dashboard sessions and rate limits.

use crate::api::ApiError;
use easydb_engine::query::parser::Params;
use easydb_engine::*;
use parking_lot::{Mutex, RwLock};
use serde_json::{Map, Value as Json, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

const SESSION_LIFE: Duration = Duration::from_secs(12 * 3600);
/// A sign-in link from `easydb open` works once, and only for a minute.
const CODE_LIFE: Duration = Duration::from_secs(60);
/// The CLI on this machine, or a dashboard session it opened.
const LOCAL: &str = "local";
const MAX_FAILED_LOGINS_PER_MINUTE: u32 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Read,
    Create,
    Update,
    Delete,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Read => "read",
            Action::Create => "create",
            Action::Update => "update",
            Action::Delete => "delete",
        }
    }
    fn parse(s: &str) -> Option<Action> {
        [Action::Read, Action::Create, Action::Update, Action::Delete]
            .into_iter()
            .find(|a| a.as_str() == s)
    }
}

/// New permissions may only name collections that can exist. Stored ones are not checked again.
fn check_names(p: &Permissions) -> Result<(), ApiError> {
    match p
        .keys()
        .find(|c| *c != "*" && check_collection_name(c).is_err())
    {
        Some(c) => Err(ApiError::new(
            400,
            "BAD_REQUEST",
            format!("'{c}' is not a collection name"),
        )
        .hint("Use the name of a collection, or * for all of them")),
        None => Ok(()),
    }
}

/// Collection name (or `*`) to allowed actions.
pub type Permissions = BTreeMap<String, Vec<Action>>;

#[derive(Debug, Clone)]
pub struct Key {
    pub id: String,
    pub name: String,
    pub admin: bool,
    pub permissions: Permissions,
    hash: String,
    created_at: Value,
}

/// Who is making a request.
#[derive(Debug, Clone)]
pub struct Principal {
    pub id: String,
    pub name: String,
    pub admin: bool,
    pub dashboard: bool,
    pub permissions: Permissions,
}

impl Principal {
    pub fn can(&self, collection: &str, a: Action) -> bool {
        let has = |c: &str| self.permissions.get(c).is_some_and(|v| v.contains(&a));
        self.admin || has(collection) || has("*")
    }
    pub fn need(&self, collection: &str, a: Action) -> Result<(), ApiError> {
        if self.can(collection, a) {
            return Ok(());
        }
        // The name is left out: a query for `secret` finds `secrets`, and repeating the found name
        // would tell the caller that it exists.
        Err(ApiError::new(
            403,
            "FORBIDDEN",
            format!(
                "This API key does not have {} access to that collection",
                a.as_str()
            ),
        ))
    }
    pub fn need_admin(&self) -> Result<(), ApiError> {
        if self.admin {
            Ok(())
        } else {
            Err(ApiError::new(
                403,
                "FORBIDDEN",
                "This needs an admin API key",
            ))
        }
    }
    pub fn sees(&self, collection: &str) -> bool {
        self.admin
            || self.permissions.contains_key(collection)
            || self.permissions.contains_key("*")
    }
}

pub fn random_hex(bytes: usize) -> Result<String> {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b)
        .map_err(|e| Error::new(ErrorCode::Io, format!("No system randomness: {e}")))?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

/// Keys carry 192 random bits, so one SHA-256 is enough; slow hashes are for guessable passwords.
fn hash(secret: &str) -> String {
    Sha256::digest(secret.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A stable name for a folder. It is not a secret.
pub fn short_id(text: &str) -> String {
    hash(text)[..8].to_string()
}

fn same(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

pub fn parse_permissions(j: &Json) -> Result<Permissions, ApiError> {
    let bad = |m: String| ApiError::new(400, "BAD_REQUEST", m);
    let o = j.as_object().ok_or_else(|| {
        bad("permissions must be an object such as {\"leads\": [\"create\"]}".into())
    })?;
    if o.is_empty() || o.len() > 200 {
        return Err(bad("Give the key access to at least one collection".into()));
    }
    let mut out = Permissions::new();
    for (c, list) in o {
        let list = list
            .as_array()
            .filter(|l| !l.is_empty())
            .ok_or_else(|| bad(format!("Permissions for '{c}' must be a list")))?;
        let mut actions = vec![];
        for a in list {
            actions.push(a.as_str().and_then(Action::parse).ok_or_else(|| {
                bad(format!(
                    "{a} is not a permission. Use read, create, update, delete"
                ))
            })?);
        }
        actions.sort();
        actions.dedup();
        out.insert(c.clone(), actions);
    }
    Ok(out)
}

fn permissions_json(p: &Permissions) -> Json {
    Json::Object(
        p.iter()
            .map(|(k, v)| (k.clone(), v.iter().map(|a| a.as_str()).collect()))
            .collect::<Map<_, _>>(),
    )
}

/// Tokens refill continuously up to one minute's worth.
#[derive(Default)]
struct Buckets(Mutex<HashMap<String, (f64, Instant)>>);

impl Buckets {
    /// Returns how many seconds to wait when the limit is reached.
    fn take(&self, who: &str, per_minute: u32) -> Result<(), u64> {
        let (now, cap) = (Instant::now(), f64::from(per_minute));
        let mut map = self.0.lock();
        if map.len() > 10_000 {
            map.retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(60));
        }
        let b = map.entry(who.to_string()).or_insert((cap, now));
        b.0 = (b.0 + now.duration_since(b.1).as_secs_f64() * cap / 60.0).min(cap);
        b.1 = now;
        if b.0 < 1.0 {
            return Err(((1.0 - b.0) * 60.0 / cap).ceil() as u64);
        }
        b.0 -= 1.0;
        Ok(())
    }
}

/// Keys and the audit trail live in their own database, so restoring a backup never changes access.
pub struct Auth {
    db: Database,
    keys: RwLock<HashMap<String, Key>>,
    last_used: Mutex<HashMap<String, i64>>,
    sessions: Mutex<HashMap<String, (String, Instant)>>,
    codes: Mutex<HashMap<String, Instant>>,
    requests: Buckets,
    failures: Buckets,
    /// Lets the CLI on this machine talk to this running server. Never stored in the database.
    local_token_hash: String,
}

fn too_many(wait: u64) -> ApiError {
    let mut e = ApiError::new(429, "RATE_LIMITED", "Too many requests")
        .hint(format!("Try again in {wait} seconds"));
    e.retry_after = Some(wait);
    e
}

impl Auth {
    pub fn open(db: Database, local_token: &str) -> Result<Auth> {
        for name in ["keys", "events"] {
            if db
                .collection(name)
                .is_err_and(|e| e.code == ErrorCode::CollectionNotFound)
            {
                db.create_collection(&CollectionDef::new(name))?;
            }
        }
        let auth = Auth {
            db,
            keys: RwLock::default(),
            last_used: Mutex::default(),
            sessions: Mutex::default(),
            codes: Mutex::default(),
            requests: Buckets::default(),
            failures: Buckets::default(),
            local_token_hash: hash(local_token),
        };
        let rows = auth.db.get(&GetQuery {
            collection: "keys".into(),
            ..Default::default()
        })?;
        for r in rows.records {
            let text = |k: &str| r.get(k).and_then(Value::as_str).map(str::to_string);
            let key = (|| {
                let permissions = r.get("permissions")?.to_json();
                Some(Key {
                    id: text("id")?,
                    name: text("name")?,
                    admin: *r.get("admin")? == Value::Bool(true),
                    permissions: if permissions.as_object()?.is_empty() {
                        Permissions::new()
                    } else {
                        parse_permissions(&permissions).ok()?
                    },
                    hash: text("hash")?,
                    created_at: r.get("createdAt")?.clone(),
                })
            })();
            let key =
                key.ok_or_else(|| Error::new(ErrorCode::Corrupt, "A stored API key is damaged"))?;
            auth.keys.write().insert(key.id.clone(), key);
        }
        Ok(auth)
    }

    fn key_record(k: &Key) -> Value {
        Value::Object(vec![
            ("id".into(), Value::String(k.id.clone())),
            ("name".into(), Value::String(k.name.clone())),
            ("admin".into(), Value::Bool(k.admin)),
            (
                "permissions".into(),
                Value::from_json(&permissions_json(&k.permissions))
                    .expect("permissions were validated"),
            ),
            ("hash".into(), Value::String(k.hash.clone())),
            ("createdAt".into(), k.created_at.clone()),
        ])
    }

    fn key_json(&self, k: &Key) -> Json {
        json!({
            "id": k.id,
            "name": k.name,
            "admin": k.admin,
            "permissions": permissions_json(&k.permissions),
            "createdAt": k.created_at.to_json(),
            "lastUsedAt": self.last_used.lock().get(&k.id).map(|t| Value::Date(*t).to_json()),
        })
    }

    pub fn list(&self) -> Json {
        let keys = self.keys.read();
        let mut list: Vec<_> = keys.values().collect();
        list.sort_by(|a, b| a.created_at.total_cmp(&b.created_at).then(a.id.cmp(&b.id)));
        list.into_iter().map(|k| self.key_json(k)).collect()
    }

    pub fn count(&self) -> usize {
        self.keys.read().len()
    }

    /// The secret is returned once and only its hash is kept.
    pub fn create(
        &self,
        name: &str,
        admin: bool,
        permissions: Permissions,
    ) -> Result<(String, Json), ApiError> {
        let name = name.trim();
        if name.is_empty() || name.len() > 100 {
            return Err(ApiError::new(
                400,
                "BAD_REQUEST",
                "A key needs a name of at most 100 characters",
            ));
        }
        if admin != permissions.is_empty() {
            return Err(ApiError::new(
                400,
                "BAD_REQUEST",
                "A key is either admin or has permissions, not both",
            ));
        }
        check_names(&permissions)?;
        let id = random_hex(6)?;
        let secret = format!("edb_{id}_{}", random_hex(24)?);
        let key = Key {
            id: id.clone(),
            name: name.into(),
            admin,
            permissions,
            hash: hash(&secret),
            created_at: Value::Date(value::now_ms()),
        };
        let mut keys = self.keys.write();
        if keys.len() >= 1000 {
            return Err(ApiError::new(
                400,
                "BAD_REQUEST",
                "There are already 1000 keys. Revoke some first",
            ));
        }
        self.db.execute(&Statement::Add {
            collection: "keys".into(),
            records: vec![Self::key_record(&key)],
        })?;
        let shown = self.key_json(&key);
        keys.insert(id, key);
        Ok((secret, shown))
    }

    fn missing() -> ApiError {
        ApiError::new(404, "KEY_NOT_FOUND", "There is no API key with that id")
    }

    pub fn set_permissions(&self, id: &str, permissions: Permissions) -> Result<Json, ApiError> {
        check_names(&permissions)?;
        let mut keys = self.keys.write();
        let mut key = keys.get(id).cloned().ok_or_else(Self::missing)?;
        if key.admin {
            return Err(ApiError::new(
                400,
                "BAD_REQUEST",
                "An admin key can already do everything",
            ));
        }
        key.permissions = permissions;
        let Value::Object(fields) = Self::key_record(&key) else {
            unreachable!()
        };
        let set = fields
            .into_iter()
            .filter(|(k, _)| k == "permissions")
            .map(|(k, v)| (vec![k], v))
            .collect();
        self.db.execute(&Statement::Update {
            collection: "keys".into(),
            filter: Some(Expr::by_id(id)),
            set,
            unset: vec![],
        })?;
        let shown = self.key_json(&key);
        keys.insert(id.into(), key);
        Ok(shown)
    }

    pub fn revoke(&self, id: &str) -> Result<String, ApiError> {
        let mut keys = self.keys.write();
        let key = keys.get(id).ok_or_else(Self::missing)?;
        if key.admin && keys.values().filter(|k| k.admin).count() == 1 {
            return Err(
                ApiError::new(400, "LAST_ADMIN_KEY", "This is the only admin key")
                    .hint("Create another admin key first"),
            );
        }
        self.db.execute(&Statement::Delete {
            collection: "keys".into(),
            filter: Some(Expr::by_id(id)),
        })?;
        self.sessions.lock().retain(|_, (k, _)| k != id);
        Ok(keys.remove(id).expect("checked above").name)
    }

    fn principal(&self, id: &str, dashboard: bool) -> Option<Principal> {
        if id == LOCAL {
            return Some(Principal {
                id: LOCAL.into(),
                name: "This computer".into(),
                admin: true,
                dashboard,
                permissions: Permissions::new(),
            });
        }
        let keys = self.keys.read();
        let k = keys.get(id)?;
        self.last_used.lock().insert(id.into(), value::now_ms());
        Some(Principal {
            id: k.id.clone(),
            name: k.name.clone(),
            admin: k.admin,
            dashboard,
            permissions: k.permissions.clone(),
        })
    }

    /// Checks a secret. Wrong guesses from one address are limited, but they never block a correct
    /// key: behind a reverse proxy everyone shares one address.
    pub fn check_key(
        &self,
        secret: &str,
        from: &str,
        per_minute: u32,
    ) -> Result<Principal, ApiError> {
        if same(&hash(secret), &self.local_token_hash) {
            return Ok(Principal {
                id: LOCAL.into(),
                name: "Command line".into(),
                admin: true,
                dashboard: false,
                permissions: Permissions::new(),
            });
        }
        let id = secret
            .strip_prefix("edb_")
            .and_then(|s| s.split_once('_'))
            .map_or("", |s| s.0);
        let known = self
            .keys
            .read()
            .get(id)
            .is_some_and(|k| same(&k.hash, &hash(secret)));
        let Some(p) = known.then(|| self.principal(id, false)).flatten() else {
            self.failures
                .take(from, MAX_FAILED_LOGINS_PER_MINUTE)
                .map_err(too_many)?;
            return Err(ApiError::new(
                401,
                "UNAUTHORIZED",
                "This API key is not valid",
            ));
        };
        self.requests.take(id, per_minute).map_err(too_many)?;
        Ok(p)
    }

    pub fn start_session(
        &self,
        secret: &str,
        from: &str,
        per_minute: u32,
    ) -> Result<String, ApiError> {
        let p = self.check_key(secret, from, per_minute)?;
        if !p.admin || p.id == LOCAL {
            return Err(ApiError::new(
                403,
                "FORBIDDEN",
                "The dashboard needs an admin API key",
            ));
        }
        self.new_session(p.id)
    }

    fn new_session(&self, id: String) -> Result<String, ApiError> {
        let token = random_hex(32)?;
        let mut s = self.sessions.lock();
        s.retain(|_, (_, end)| *end > Instant::now());
        s.insert(hash(&token), (id, Instant::now() + SESSION_LIFE));
        Ok(token)
    }

    /// Only the CLI may ask: it proved that it can read this user's private files.
    pub fn login_code(&self, who: &Principal) -> Result<String, ApiError> {
        if who.id != LOCAL || who.dashboard {
            return Err(ApiError::new(
                403,
                "FORBIDDEN",
                "Only the easydb command on this computer can do this",
            ));
        }
        let code = random_hex(32)?;
        let mut codes = self.codes.lock();
        codes.retain(|_, end| *end > Instant::now());
        codes.insert(hash(&code), Instant::now() + CODE_LIFE);
        Ok(code)
    }

    pub fn session_from_code(&self, code: &str, from: &str) -> Result<String, ApiError> {
        let end = self.codes.lock().remove(&hash(code));
        if end.is_none_or(|end| end <= Instant::now()) {
            self.failures
                .take(from, MAX_FAILED_LOGINS_PER_MINUTE)
                .map_err(too_many)?;
            return Err(ApiError::new(
                401,
                "UNAUTHORIZED",
                "This sign-in link was already used or is too old",
            )
            .hint("Run easydb open again"));
        }
        self.new_session(LOCAL.into())
    }

    pub fn session(&self, token: &str, per_minute: u32) -> Result<Principal, ApiError> {
        let id = self
            .sessions
            .lock()
            .get(&hash(token))
            .filter(|(_, end)| *end > Instant::now())
            .map(|(id, _)| id.clone());
        let p = id.and_then(|id| self.principal(&id, true));
        let p = p.ok_or_else(|| ApiError::new(401, "UNAUTHORIZED", "Please sign in"))?;
        self.requests.take(&p.id, per_minute).map_err(too_many)?;
        Ok(p)
    }

    pub fn end_session(&self, token: &str) {
        self.sessions.lock().remove(&hash(token));
    }

    /// Records an administrative change so it can be reviewed later, even after a restart.
    pub fn audit(&self, who: &str, what: &str) -> Result<()> {
        let e = Value::Object(vec![
            ("at".into(), Value::Date(value::now_ms())),
            ("who".into(), Value::String(who.into())),
            ("what".into(), Value::String(what.into())),
        ]);
        self.db.execute(&Statement::Add {
            collection: "events".into(),
            records: vec![e],
        })?;
        Ok(())
    }

    pub fn events(&self) -> Result<Json> {
        let Outcome::Records(r) = self.db.query("show the last 200 events", &Params::new())? else {
            unreachable!()
        };
        Ok(r.records.iter().map(Value::to_json).collect())
    }
}
