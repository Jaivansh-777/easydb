mod client;
mod show;

use clap::{Parser, Subcommand};
use client::{Client, running};
use easydb_server::{App, CONFIG_FILE, Config, Server};
use serde_json::{Value as Json, json};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// EasyDB: a database anyone can understand.
#[derive(Parser)]
#[command(name = "easydb", version, disable_help_subcommand = true)]
struct Cli {
    /// The configuration file to use
    #[arg(long, global = true, default_value = CONFIG_FILE, value_name = "FILE")]
    config: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Open a database in your browser, creating it first if needed: easydb open shop
    Open {
        /// The database's folder. Without it, the database in this folder is opened
        folder: Option<PathBuf>,
        /// Print the sign-in link instead of starting a browser
        #[arg(long)]
        no_browser: bool,
    },
    /// Create a new database in this folder
    Init,
    /// Start the database, the API and the dashboard
    Start {
        /// Keep running after this terminal is closed
        #[arg(long, short)]
        background: bool,
        /// Address to listen on, instead of the one in the configuration file
        #[arg(long)]
        host: Option<String>,
    },
    /// Stop the running database
    Stop,
    /// Show whether the database is running and what it holds
    Status,
    /// List collections
    Collections,
    /// Run one query, for example: easydb query 'show all customers'
    Query {
        text: String,
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Type queries one after another
    Shell,
    /// Save a copy of all data to a file
    Backup {
        /// Defaults to easydb-backup-<time>.easydb
        file: Option<PathBuf>,
    },
    /// Replace all data with a backup file
    Restore {
        file: PathBuf,
        /// Do not ask first
        #[arg(long)]
        yes: bool,
    },
    /// Check every page, record and index for damage
    Check,
    /// Manage API keys
    #[command(subcommand)]
    Keys(Keys),
    /// Show the version
    Version,
}

#[derive(Subcommand)]
enum Keys {
    /// List API keys
    List,
    /// Create a key, for example: easydb keys create website --allow leads:create
    Create {
        name: String,
        /// Full access, for the dashboard and trusted tools
        #[arg(long, conflicts_with = "allow", required_unless_present = "allow")]
        admin: bool,
        /// <collection>:<read,create,update,delete>. Can be repeated
        #[arg(long, value_name = "COLLECTION:ACTIONS")]
        allow: Vec<String>,
    },
    /// Revoke a key by its id
    Revoke { id: String },
}

pub struct Fail {
    pub message: String,
    pub hint: Option<String>,
    pub position: Option<(usize, usize)>,
}

impl Fail {
    pub fn new(message: impl Into<String>) -> Self {
        Fail {
            message: message.into(),
            hint: None,
            position: None,
        }
    }
    pub fn hint(mut self, h: impl Into<String>) -> Self {
        self.hint = Some(h.into());
        self
    }
    fn print(&self) {
        eprintln!("Error: {}", self.message);
        if let Some(h) = &self.hint {
            eprintln!("  {h}");
        }
    }
}

impl From<easydb_engine::Error> for Fail {
    fn from(e: easydb_engine::Error) -> Self {
        Fail {
            message: e.message,
            hint: e.hint,
            position: e.span,
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match execute(&cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            e.print();
            ExitCode::FAILURE
        }
    }
}

/// Loads the configuration and resolves the data folder next to it.
fn load(path: &Path) -> Result<Config, Fail> {
    let mut c = Config::load(path)?;
    if c.data_dir.is_relative() {
        c.data_dir = path.parent().unwrap_or(Path::new("")).join(&c.data_dir);
    }
    Ok(c)
}

fn execute(cli: &Cli) -> Result<(), Fail> {
    let connect = || Client::connect(&load(&cli.config)?);
    match &cli.command {
        Command::Version => println!("easydb {}", env!("CARGO_PKG_VERSION")),
        Command::Open { folder, no_browser } => open(&cli.config, folder.as_deref(), *no_browser)?,
        Command::Init => init(&cli.config)?,
        Command::Start { background, host } => start(&cli.config, *background, host.as_deref())?,
        Command::Stop => stop(&load(&cli.config)?)?,
        Command::Status => status(&load(&cli.config)?)?,
        Command::Collections => {
            show::collections(&connect()?.call("GET", "/v1/collections", Json::Null)?)
        }
        Command::Query { text, json } => {
            let r = connect()?
                .call("POST", "/v1/query", json!({ "query": text }))
                .inspect_err(|e| point_at(text, e))?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&r).expect("JSON prints"))
            } else {
                show::result(&r)
            }
        }
        Command::Shell => shell(&connect()?)?,
        Command::Backup { file } => backup(&connect()?, file.as_deref())?,
        Command::Restore { file, yes } => restore(&connect()?, file, *yes)?,
        Command::Check => {
            let c = connect()?;
            let r = progress("Checking", || c.call("POST", "/v1/check", Json::Null))?;
            if r["ok"] != true {
                return Err(Fail::new(format!(
                    "Damage found: {}",
                    r["problem"].as_str().unwrap_or("unknown")
                ))
                .hint("Restore from your latest backup: easydb restore <file>"));
            }
            println!(
                "No problems found. Collections: {}, records: {}, index entries: {}, pages: {}",
                r["collections"], r["records"], r["indexEntries"], r["pages"]
            );
        }
        Command::Keys(k) => keys(&connect()?, k)?,
    }
    Ok(())
}

/// From nothing to a signed-in dashboard in one step.
fn open(config: &Path, folder: Option<&Path>, no_browser: bool) -> Result<(), Fail> {
    let path = folder.map_or_else(|| config.to_path_buf(), |f| f.join(CONFIG_FILE));
    if !path.exists() {
        let Some(folder) = folder else {
            return Err(Fail::new("There is no database in this folder")
                .hint("Create one with a name you like: easydb open shop"));
        };
        std::fs::create_dir_all(folder)
            .map_err(|e| Fail::new(format!("Cannot create {}: {e}", folder.display())))?;
        let mut config = Config::default();
        (config.dashboard_port, config.api_port) = free_ports()?;
        create(&path, &config)?;
        println!("Created the database {}", folder.display());
    }
    let config = load(&path)?;
    if running(&config).is_none() {
        if !config.data_dir.join("data.edb").exists() {
            return Err(Fail::new("There is no database here yet").hint("Run: easydb init"));
        }
        start_in_background(&path, &config, None)?;
    }
    let client = Client::connect(&config)?;
    let Client::Running { dashboard, .. } = &client else {
        return Err(Fail::new("EasyDB stopped again").hint("Try: easydb start"));
    };
    if !easydb_server::dashboard_built() {
        return Err(Fail::new("This build does not include the dashboard")
            .hint("Build it first. See docs/INSTALLATION.md"));
    }
    let made = client.call("POST", "/v1/login-code", Json::Null)?;
    // The part after # is never sent over the network or written to a log.
    let link = format!("{dashboard}/#code={}", made["code"].as_str().unwrap_or(""));
    if no_browser {
        println!("Open this link within a minute. It works once:\n\n  {link}");
    } else if browse(&link) {
        println!("Opened {dashboard} in your browser");
        println!(
            "It keeps running. To stop it: easydb stop --config {}",
            path.display()
        );
    } else {
        println!("No browser could be started. Open this link within a minute:\n\n  {link}");
    }
    Ok(())
}

fn browse(link: &str) -> bool {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let null = std::process::Stdio::null;
    std::process::Command::new(program)
        .arg(link)
        .stdin(null())
        .stdout(null())
        .stderr(null())
        .spawn()
        .is_ok()
}

/// Two neighbouring free ports, so several databases can run at the same time.
fn free_ports() -> Result<(u16, u16), Fail> {
    let free = |p: u16| std::net::TcpListener::bind(("127.0.0.1", p)).is_ok();
    (8080..8280)
        .step_by(2)
        .find(|&p| free(p) && free(p + 1))
        .map(|p| (p, p + 1))
        .ok_or_else(|| Fail::new("No free ports between 8080 and 8280"))
}

fn init(path: &Path) -> Result<(), Fail> {
    if path.exists() {
        return Err(Fail::new(format!("{} already exists", path.display()))
            .hint("This folder already has a database. Start it with: easydb start"));
    }
    let app = create(path, &Config::default())?;
    println!("Created {}", path.display());
    if let Some(k) = app.first_key()? {
        println!("\nYour admin key (shown only once, so save it now):\n\n  {k}\n");
        println!("Use it to sign in to the dashboard. Never put it inside a web page.");
    }
    println!("\nNext: easydb start");
    Ok(())
}

fn create(path: &Path, config: &Config) -> Result<std::sync::Arc<App>, Fail> {
    let folder = path
        .parent()
        .unwrap_or(Path::new(""))
        .join(&config.data_dir);
    if folder.join("data.edb").exists() {
        return Err(
            Fail::new(format!("{} already holds a database", folder.display()))
                .hint("Move it away first, or put easydb.json back"),
        );
    }
    let app = App::open(
        Config {
            data_dir: folder.clone(),
            ..config.clone()
        },
        None,
        &App::new_token()?,
    )?;
    std::fs::write(folder.join(".gitignore"), "*\n").map_err(easydb_engine::Error::from)?;
    config.save(path)?;
    Ok(app)
}

fn start(path: &Path, background: bool, host: Option<&str>) -> Result<(), Fail> {
    let mut config = load(path)?;
    if let Some(h) = host {
        config.host = h.into();
    }
    if let Some(r) = running(&config) {
        return Err(
            Fail::new("EasyDB is already running").hint(format!("Dashboard: {}", r.dashboard))
        );
    }
    if !config.data_dir.join("data.edb").exists() {
        return Err(Fail::new("There is no database here yet").hint("Run: easydb init"));
    }
    if background {
        start_in_background(path, &config, host)?;
        if let Some(r) = running(&config) {
            println!(
                "EasyDB is running\n  API        {}\n  Dashboard  {}\n  Log        {}\n\nStop it with: easydb stop",
                r.api,
                r.dashboard,
                config.data_dir.join("server.log").display()
            );
        }
        return Ok(());
    }
    let open_to_network = !["127.0.0.1", "localhost", "::1"].contains(&config.host.as_str());
    let absolute = std::path::absolute(path).map_err(|e| Fail::new(e.to_string()))?;
    let dir = config.data_dir.clone();
    let rt = tokio::runtime::Runtime::new().map_err(|e| Fail::new(e.to_string()))?;
    rt.block_on(async {
        println!("\nEASYDB {}\n", env!("CARGO_PKG_VERSION"));
        let server = Server::start(config, Some(absolute)).await?;
        println!("  Storage opened    {}", dir.display());
        // This runs a real sentence through the parser before saying that it works.
        easydb_engine::query::parse("show all customers where age is above 18", &Default::default())?;
        println!("  Query parser      ready");
        println!("  API               {}", server.api_url()?);
        if easydb_server::dashboard_built() {
            println!("  Dashboard         {}", server.dashboard_url()?);
        } else {
            println!("  Dashboard         not included in this build");
        }
        if open_to_network {
            println!("\n  Other machines can reach this server. Put HTTPS in front of it (docs/SELF_HOSTING.md).");
        }
        println!("\nReady for queries. Press Ctrl+C to stop.");
        server.run().await?;
        println!("\nEasyDB stopped. All data is saved.");
        Ok(())
    })
}

fn start_in_background(path: &Path, config: &Config, host: Option<&str>) -> Result<(), Fail> {
    let io = |e: std::io::Error| Fail::new(format!("Could not start in the background: {e}"));
    let log = config.data_dir.join("server.log");
    let out = easydb_engine::private_file()
        .create(true)
        .append(true)
        .open(&log)
        .map_err(io)?;
    let mut cmd = std::process::Command::new(std::env::current_exe().map_err(io)?);
    cmd.arg("--config")
        .arg(path)
        .arg("start")
        .stdin(std::process::Stdio::null())
        .stdout(out.try_clone().map_err(io)?)
        .stderr(out);
    if let Some(h) = host {
        cmd.args(["--host", h]);
    }
    // Its own group, so closing this terminal does not stop it.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd.spawn().map_err(io)?;
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_secs(60) {
        if running(config).is_some() {
            return Ok(());
        }
        if child.try_wait().map_err(io)?.is_some() {
            let text = std::fs::read_to_string(&log).unwrap_or_default();
            let last = text.rfind("Error:").map_or("", |i| text[i + 6..].trim());
            return Err(Fail::new(format!("EasyDB did not start. {last}"))
                .hint(format!("Full log: {}", log.display())));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(Fail::new("EasyDB is taking longer than a minute to start")
        .hint(format!("It may still be recovering. See {}", log.display())))
}

fn stop(config: &Config) -> Result<(), Fail> {
    if running(config).is_none() {
        return Err(Fail::new("EasyDB is not running"));
    }
    Client::connect(config)?.call("POST", "/v1/shutdown", Json::Null)?;
    let begin = Instant::now();
    while config.data_dir.join(easydb_server::RUNTIME_FILE).exists() {
        if begin.elapsed() > Duration::from_secs(30) {
            return Err(Fail::new("EasyDB was asked to stop but is still running"));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("EasyDB stopped");
    Ok(())
}

fn status(config: &Config) -> Result<(), Fail> {
    let c = Client::connect(config)?;
    let s = c.call("GET", "/v1/status", Json::Null)?;
    match &c {
        Client::Running { api, dashboard, .. } => {
            println!("EasyDB {} is running", s["version"].as_str().unwrap_or(""));
            println!(
                "  API          {api}\n  Dashboard    {dashboard}\n  Running for  {}",
                show::duration(s["uptimeSeconds"].as_u64().unwrap_or(0))
            );
        }
        Client::Direct { .. } => {}
    }
    println!(
        "  Collections  {}\n  Records      {}\n  Data size    {}",
        s["collections"],
        s["records"],
        show::bytes(s["dataBytes"].as_u64().unwrap_or(0))
    );
    if matches!(c, Client::Direct { .. }) {
        return Err(Fail::new("EasyDB is not running").hint("Start it with: easydb start"));
    }
    if s["writesStopped"] == true {
        return Err(Fail::new("A disk error stopped all writes")
            .hint("Check the disk, then restart EasyDB"));
    }
    Ok(())
}

/// Shows a moving mark while real work runs. It never invents a percentage.
fn progress<T>(label: &str, work: impl FnOnce() -> Result<T, Fail> + Send) -> Result<T, Fail>
where
    T: Send,
{
    if !std::io::stderr().is_terminal() {
        return work();
    }
    std::thread::scope(|s| {
        let job = s.spawn(work);
        let begin = Instant::now();
        for mark in ['|', '/', '-', '\\'].into_iter().cycle() {
            if job.is_finished() {
                break;
            }
            if begin.elapsed() > Duration::from_millis(200) {
                eprint!("\r{label} {mark} {:.0}s ", begin.elapsed().as_secs_f32());
                let _ = std::io::stderr().flush();
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        eprint!("\r\x1b[K");
        job.join()
            .unwrap_or_else(|_| Err(Fail::new("The command crashed")))
    })
}

fn backup(c: &Client, file: Option<&Path>) -> Result<(), Fail> {
    let made = progress("Copying", || c.call("POST", "/v1/backups", Json::Null))?;
    let name = made["name"].as_str().unwrap_or_default().to_string();
    let target = file.map_or_else(
        || PathBuf::from(format!("easydb-{name}")),
        Path::to_path_buf,
    );
    if target.exists() {
        return Err(Fail::new(format!("{} already exists", target.display()))
            .hint("Choose another file name"));
    }
    let bytes = progress("Saving", || c.download(&format!("/v1/backups/{name}")))?;
    let io = |e: std::io::Error| Fail::new(format!("Cannot write {}: {e}", target.display()));
    let mut f = easydb_engine::private_file()
        .create_new(true)
        .open(&target)
        .map_err(io)?;
    // Half a backup must not be left under a name that looks finished.
    f.write_all(&bytes)
        .and_then(|()| f.sync_all())
        .map_err(|e| {
            let _ = std::fs::remove_file(&target);
            io(e)
        })?;
    // The copy inside the data folder was only a step on the way to this file.
    c.call("DELETE", &format!("/v1/backups/{name}"), Json::Null)?;
    println!(
        "Saved {} ({})",
        target.display(),
        show::bytes(bytes.len() as u64)
    );
    Ok(())
}

fn restore(c: &Client, file: &Path, yes: bool) -> Result<(), Fail> {
    if !file.is_file() {
        return Err(Fail::new(format!("There is no file {}", file.display())));
    }
    if !yes {
        if !std::io::stdin().is_terminal() {
            return Err(
                Fail::new("Restoring replaces all current data").hint("Add --yes to confirm")
            );
        }
        print!(
            "This replaces all current data with {}. Continue? [y/N] ",
            file.display()
        );
        let _ = std::io::stdout().flush();
        let mut answer = String::new();
        std::io::stdin()
            .read_line(&mut answer)
            .map_err(|e| Fail::new(e.to_string()))?;
        if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
            println!("Nothing was changed");
            return Ok(());
        }
    }
    let up = progress("Reading", || c.upload("/v1/backups/upload", file))?;
    let name = up["name"].as_str().unwrap_or_default().to_string();
    let result = progress("Restoring", || {
        c.call("POST", &format!("/v1/backups/{name}/restore"), Json::Null)
    });
    let cleaned = c.call("DELETE", &format!("/v1/backups/{name}"), Json::Null);
    let r = result?;
    println!(
        "Restored. Records: {}, collections: {}",
        r["records"], r["collections"]
    );
    println!(
        "The previous data was kept as backup {}",
        r["previousDataSavedAs"].as_str().unwrap_or("")
    );
    cleaned.map(|_| ())
}

fn keys(c: &Client, k: &Keys) -> Result<(), Fail> {
    match k {
        Keys::List => show::keys(&c.call("GET", "/v1/keys", Json::Null)?),
        Keys::Create { name, admin, allow } => {
            let mut body = json!({ "name": name, "admin": admin });
            if !allow.is_empty() {
                body["permissions"] = json!({});
            }
            for a in allow {
                let (collection, actions) = a.split_once(':').ok_or_else(|| {
                    Fail::new(format!("'{a}' is not a permission"))
                        .hint("Write it like leads:create or products:read,update")
                })?;
                body["permissions"][collection] = actions.split(',').map(str::trim).collect();
            }
            let r = c.call("POST", "/v1/keys", body)?;
            println!(
                "Created key \"{}\" (shown only once, so save it now):\n\n  {}\n",
                r["name"].as_str().unwrap_or(""),
                r["secret"].as_str().unwrap_or("")
            );
        }
        Keys::Revoke { id } => {
            c.call("DELETE", &format!("/v1/keys/{id}"), Json::Null)?;
            println!("Revoked {id}");
        }
    }
    Ok(())
}

/// Marks the wrong part of a query, like a teacher's underline.
fn point_at(text: &str, e: &Fail) {
    if let Some((at, len)) = e.position
        && len > 0
        && !text.contains('\n')
    {
        eprintln!("  {text}\n  {}{}", " ".repeat(at), "^".repeat(len));
    }
}

const SHELL_HELP: &str = "\
Try:
  show all customers
  find customers where age is greater than 18
  add customer with name \"Rahul\" and city \"Sirsa\"
  update customer where name is \"Rahul\" set city to \"Hisar\"
  delete customer where name is \"Rahul\"

  collections   list collections
  exit          leave (or press Ctrl+D)";

fn shell(c: &Client) -> Result<(), Fail> {
    let interactive = std::io::stdin().is_terminal();
    let mut failed = false;
    let mut line = |text: &str| -> bool {
        match text.trim().trim_end_matches(';') {
            "" => {}
            "exit" | "quit" => return false,
            "help" => println!("{SHELL_HELP}"),
            "collections" => match c.call("GET", "/v1/collections", Json::Null) {
                Ok(j) => show::collections(&j),
                Err(e) => e.print(),
            },
            q => match c.call("POST", "/v1/query", json!({ "query": q })) {
                Ok(r) => show::result(&r),
                Err(e) => {
                    failed = true;
                    point_at(q, &e);
                    e.print();
                }
            },
        }
        true
    };
    if !interactive {
        for l in std::io::stdin().lines() {
            if !line(&l.map_err(|e| Fail::new(e.to_string()))?) {
                break;
            }
        }
        return if failed {
            Err(Fail::new("Some queries failed"))
        } else {
            Ok(())
        };
    }
    println!(
        "EasyDB {}. Type a query, or 'help'.",
        env!("CARGO_PKG_VERSION")
    );
    let mut editor = rustyline::DefaultEditor::new().map_err(|e| Fail::new(e.to_string()))?;
    loop {
        match editor.readline("easydb> ") {
            Ok(l) => {
                let _ = editor.add_history_entry(&l);
                if !line(&l) {
                    return Ok(());
                }
            }
            Err(rustyline::error::ReadlineError::Interrupted) => {}
            Err(rustyline::error::ReadlineError::Eof) => return Ok(()),
            Err(e) => return Err(Fail::new(e.to_string())),
        }
    }
}
