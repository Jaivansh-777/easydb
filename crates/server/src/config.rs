use easydb_engine::{Error, ErrorCode, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const CONFIG_FILE: &str = "easydb.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Config {
    /// Relative paths start from the folder that holds easydb.json.
    pub data_dir: PathBuf,
    /// 127.0.0.1 keeps the database private to this machine.
    pub host: String,
    pub api_port: u16,
    pub dashboard_port: u16,
    pub cache_mb: usize,
    pub max_body_mb: usize,
    pub max_rows: usize,
    pub query_timeout_ms: u64,
    /// Requests each API key may make per minute.
    pub rate_limit_per_minute: u32,
    /// Websites allowed to call the API from a browser. Usually empty.
    pub allowed_origins: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            data_dir: "easydb-data".into(),
            host: "127.0.0.1".into(),
            api_port: 8081,
            dashboard_port: 8080,
            cache_mb: 64,
            max_body_mb: 5,
            max_rows: 1000,
            query_timeout_ms: 10_000,
            rate_limit_per_minute: 6000,
            allowed_origins: vec![],
        }
    }
}

fn bad(message: String) -> Error {
    Error::new(ErrorCode::BadRequest, message)
}

impl Config {
    pub fn load(path: &Path) -> Result<Config> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            bad(format!("Cannot read {}: {e}", path.display()))
                .hint("Run 'easydb init' to create a database here")
        })?;
        let c: Config = serde_json::from_str(&text)
            .map_err(|e| bad(format!("{} has a mistake: {e}", path.display())))?;
        c.validate()?;
        Ok(c)
    }

    pub fn validate(&self) -> Result<()> {
        let range = |name: &str, v: usize, lo: usize, hi: usize| {
            if (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(bad(format!("{name} must be between {lo} and {hi}")))
            }
        };
        range("cacheMb", self.cache_mb, 1, 65_536)?;
        range("maxBodyMb", self.max_body_mb, 1, 64)?;
        range("maxRows", self.max_rows, 1, 100_000)?;
        range(
            "queryTimeoutMs",
            self.query_timeout_ms as usize,
            10,
            600_000,
        )?;
        range(
            "rateLimitPerMinute",
            self.rate_limit_per_minute as usize,
            1,
            10_000_000,
        )?;
        if self.api_port == self.dashboard_port && self.api_port != 0 {
            return Err(bad("apiPort and dashboardPort must be different".into()));
        }
        for o in &self.allowed_origins {
            let host = o.strip_prefix("https://").or(o.strip_prefix("http://"));
            if host.is_none_or(|h| h.is_empty() || h.contains(['/', '*', ' ', '@'])) {
                return Err(bad(format!("'{o}' is not a website origin"))
                    .hint("Use a form like https://example.com, without a path or *"));
            }
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(
            &tmp,
            serde_json::to_string_pretty(self).expect("config is plain data") + "\n",
        )?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}
