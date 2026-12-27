//! EasyDB server: opens the data folder, then serves the API and the dashboard.

mod api;
mod auth;
mod config;
mod web;

pub use auth::Permissions;
pub use config::{CONFIG_FILE, Config};
pub use web::built as dashboard_built;

use axum::Router;
use easydb_engine::{Database, Error, ErrorCode, Options, Result};
use parking_lot::{Mutex, RwLock};
use serde_json::{Value as Json, json};
use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::{Notify, watch};

/// The most recent requests, kept in memory only.
#[derive(Default)]
struct Activity(Mutex<(u64, VecDeque<Json>)>);

impl Activity {
    fn add(&self, j: Json) {
        let mut a = self.0.lock();
        a.0 += 1;
        a.1.push_front(j);
        a.1.truncate(300);
    }
    fn list(&self) -> Vec<Json> {
        self.0.lock().1.iter().cloned().collect()
    }
    fn total(&self) -> u64 {
        self.0.lock().0
    }
}

pub struct App {
    db: Database,
    auth: auth::Auth,
    config: RwLock<Config>,
    config_path: Option<PathBuf>,
    /// Browsers share cookies between ports, so each database needs its own cookie name.
    cookie: String,
    activity: Activity,
    started: Instant,
    stop: Notify,
}

/// Written while the server runs, readable only by this user, so the CLI can reach it.
pub const RUNTIME_FILE: &str = "server.json";

#[cfg(unix)]
fn private(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    Ok(std::fs::set_permissions(
        path,
        std::fs::Permissions::from_mode(mode),
    )?)
}
#[cfg(not(unix))]
fn private(_: &Path, _: u32) -> Result<()> {
    Ok(())
}

fn write_private(path: &Path, text: &str) -> Result<()> {
    let _ = std::fs::remove_file(path);
    std::io::Write::write_all(
        &mut easydb_engine::private_file().create_new(true).open(path)?,
        text.as_bytes(),
    )?;
    Ok(())
}

impl App {
    /// Opens the database. `config.data_dir` must already be absolute or relative to the process.
    pub fn open(
        config: Config,
        config_path: Option<PathBuf>,
        local_token: &str,
    ) -> Result<Arc<App>> {
        config.validate()?;
        let opts = Options {
            cache_bytes: config.cache_mb << 20,
            max_rows: config.max_rows,
            query_timeout: Some(Duration::from_millis(config.query_timeout_ms)),
            ..Options::default()
        };
        let db = Database::open_with(&config.data_dir, opts)?;
        private(&config.data_dir, 0o700)?;
        let system = Database::open_with(
            config.data_dir.join("system"),
            Options {
                cache_bytes: 1 << 20,
                ..Options::default()
            },
        )?;
        let folder = std::path::absolute(&config.data_dir)?;
        let cookie = format!(
            "easydb_session_{}",
            auth::short_id(&folder.to_string_lossy())
        );
        Ok(Arc::new(App {
            cookie,
            db,
            auth: auth::Auth::open(system, local_token)?,
            config: RwLock::new(config),
            config_path,
            activity: Activity::default(),
            started: Instant::now(),
            stop: Notify::new(),
        }))
    }

    /// People know a database by the name of its folder.
    fn name(&self) -> String {
        let folder = self.config_path.as_deref().and_then(Path::parent);
        let name = folder.and_then(Path::file_name);
        name.map_or("EasyDB".into(), |n| n.to_string_lossy().into_owned())
    }

    pub fn new_token() -> Result<String> {
        auth::random_hex(32)
    }

    /// Creates the first admin key when there is none.
    pub fn first_key(&self) -> Result<Option<String>> {
        if self.auth.count() > 0 {
            return Ok(None);
        }
        let made = self.auth.create("Admin", true, Permissions::new());
        let (secret, _) = made.map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("Could not create the admin key: {e:?}"),
            )
        })?;
        self.auth
            .audit("Command line", "Created the first admin API key")?;
        Ok(Some(secret))
    }

    pub fn api(self: &Arc<Self>) -> Router {
        api::router(self.clone(), false)
    }

    pub fn dashboard(self: &Arc<Self>) -> Router {
        api::router(self.clone(), true)
    }
}

pub struct Server {
    app: Arc<App>,
    api: TcpListener,
    dashboard: TcpListener,
    runtime_file: PathBuf,
}

async fn bind(host: &str, port: u16, setting: &str) -> Result<TcpListener> {
    TcpListener::bind((host, port)).await.map_err(|e| {
        Error::new(ErrorCode::Io, format!("Cannot use {host}:{port}: {e}")).hint(format!(
            "Stop the program using it, or change {setting} in {CONFIG_FILE}"
        ))
    })
}

impl Server {
    pub async fn start(config: Config, config_path: Option<PathBuf>) -> Result<Server> {
        // Ports first: a clear message beats a half-started database.
        let api = bind(&config.host, config.api_port, "apiPort").await?;
        let dashboard = bind(&config.host, config.dashboard_port, "dashboardPort").await?;
        let token = App::new_token()?;
        let runtime_file = config.data_dir.join(RUNTIME_FILE);
        let app = App::open(config, config_path, &token)?;
        let info = json!({ "pid": std::process::id(), "api": local(&api)?, "dashboard": local(&dashboard)?, "token": token });
        write_private(&runtime_file, &info.to_string())?;
        Ok(Server {
            app,
            api,
            dashboard,
            runtime_file,
        })
    }

    pub fn app(&self) -> &Arc<App> {
        &self.app
    }
    pub fn api_url(&self) -> Result<String> {
        local(&self.api)
    }
    pub fn dashboard_url(&self) -> Result<String> {
        local(&self.dashboard)
    }

    /// Serves until Ctrl+C, a termination signal or `easydb stop`, then finishes open requests.
    pub async fn run(self) -> Result<()> {
        let (tx, rx) = watch::channel(false);
        let serve = |listener: TcpListener, router: Router| {
            let mut rx = rx.clone();
            let service = router.into_make_service_with_connect_info::<SocketAddr>();
            async move {
                axum::serve(listener, service)
                    .with_graceful_shutdown(async move {
                        let _ = rx.wait_for(|stop| *stop).await;
                    })
                    .await
            }
        };
        let both = async {
            tokio::try_join!(
                serve(self.api, self.app.api()),
                serve(self.dashboard, self.app.dashboard())
            )
        };
        tokio::pin!(both);
        let result = tokio::select! {
            r = &mut both => r.map(|_| ()),
            () = signalled(&self.app) => {
                let _ = tx.send(true);
                // Idle keep-alive connections must not hold up the exit.
                let _ = tokio::time::timeout(Duration::from_secs(5), both).await;
                Ok(())
            }
        };
        let _ = std::fs::remove_file(&self.runtime_file);
        self.app.db.checkpoint()?;
        Ok(result?)
    }
}

fn local(l: &TcpListener) -> Result<String> {
    // Not `localhost`: that can also mean ::1, where another program could be listening.
    let mut a = l.local_addr()?;
    match a.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => a.set_ip(Ipv4Addr::LOCALHOST.into()),
        IpAddr::V6(ip) if ip.is_unspecified() => a.set_ip(Ipv6Addr::LOCALHOST.into()),
        _ => {}
    }
    Ok(format!("http://{a}"))
}

async fn signalled(app: &App) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { () = ctrl_c => {}, () = term => {}, () = app.stop.notified() => {} }
}
