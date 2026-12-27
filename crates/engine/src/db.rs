use crate::catalog::{self, CollectionDef, CollectionInfo, FieldDef};
use crate::check::{self, CheckReport};
use crate::error::{Error, ErrorCode, Result};
use crate::exec::{self, Limits, Outcome, Rows};
use crate::pager::*;
use crate::query::ast::{GetQuery, Statement};
use crate::query::parser::{self, Params};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Memory for recently used pages.
    pub cache_bytes: usize,
    /// Most records one query can return.
    pub max_rows: usize,
    /// Reads that take longer are stopped.
    pub query_timeout: Option<Duration>,
    /// Wait for the disk on every commit. Turning this off can lose or damage data in a
    /// power cut, so it exists only for tests and benchmarks.
    #[doc(hidden)]
    pub sync: bool,
    #[doc(hidden)]
    pub checkpoint_pages: usize,
    #[doc(hidden)]
    pub disk_hook: Option<DiskHook>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            cache_bytes: 64 << 20,
            max_rows: 1000,
            query_timeout: Some(Duration::from_secs(10)),
            sync: true,
            checkpoint_pages: 1000,
            disk_hook: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Stats {
    pub collections: usize,
    pub records: u64,
    pub data_bytes: u64,
    pub free_bytes: u64,
    pub wal_bytes: u64,
    pub commits: u64,
    pub checkpoints: u64,
    /// Log batches replayed when the database was opened.
    pub recovered: u64,
    pub writes_stopped: bool,
}

/// An open database. Share it between threads behind an `Arc`.
///
/// Isolation: write transactions run one at a time, and each read runs against one committed
/// state, so transactions are serializable. Readers do not wait while a writer works. Publishing a
/// commit is short, but it waits for reads that are already running, and new reads wait behind it.
/// So one slow read together with a commit can delay other reads until the slow one ends.
pub struct Database {
    store: Store,
    opts: Options,
    dir: PathBuf,
}

/// A read-write transaction. Nothing is visible to others until it finishes.
pub struct Transaction<'a> {
    tx: WriteTxn<'a>,
    limits: Limits,
    /// Set when a step fails, because that step may have changed some pages already.
    failed: Option<Error>,
}

impl Database {
    pub fn open(dir: impl AsRef<Path>) -> Result<Database> {
        Self::open_with(dir, Options::default())
    }

    pub fn open_with(dir: impl AsRef<Path>, opts: Options) -> Result<Database> {
        let store = Store::open(
            dir.as_ref(),
            StoreOptions {
                cache_pages: opts.cache_bytes / PAGE_SIZE,
                checkpoint_pages: opts.checkpoint_pages.max(1),
                sync: opts.sync,
                hook: opts.disk_hook,
            },
        )?;
        Ok(Database {
            store,
            opts,
            dir: dir.as_ref().to_path_buf(),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn limits(&self) -> Limits {
        Limits {
            max_rows: self.opts.max_rows,
            deadline: self.opts.query_timeout.map(|t| Instant::now() + t),
        }
    }

    /// Runs `f` atomically: every change is kept if it returns `Ok`, and none if it returns `Err`.
    /// A failed write inside `f` also undoes everything, even if `f` ignores the error.
    pub fn transaction<T>(&self, f: impl FnOnce(&mut Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut t = Transaction {
            tx: self.store.write()?,
            limits: self.limits(),
            failed: None,
        };
        let out = f(&mut t)?;
        if let Some(e) = t.failed {
            return Err(e);
        }
        t.tx.commit()?;
        Ok(out)
    }

    pub fn collections(&self) -> Result<Vec<CollectionInfo>> {
        Ok(catalog::list(&self.store.read())?
            .into_iter()
            .map(|c| c.info)
            .collect())
    }

    pub fn collection(&self, name: &str) -> Result<CollectionInfo> {
        Ok(catalog::require(&self.store.read(), name)?.info)
    }

    pub fn create_collection(&self, def: &CollectionDef) -> Result<CollectionInfo> {
        self.transaction(|t| t.create_collection(def))
    }

    pub fn drop_collection(&self, name: &str) -> Result<()> {
        self.transaction(|t| catalog::drop(&mut t.tx, name))
    }

    pub fn set_field(&self, collection: &str, field: &FieldDef) -> Result<CollectionInfo> {
        self.transaction(|t| Ok(exec::set_field(&mut t.tx, collection, field)?.info))
    }

    pub fn remove_field(&self, collection: &str, field: &str) -> Result<CollectionInfo> {
        self.transaction(|t| Ok(exec::remove_field(&mut t.tx, collection, field)?.info))
    }

    pub fn set_strict(&self, collection: &str, strict: bool) -> Result<CollectionInfo> {
        self.transaction(|t| Ok(exec::set_strict(&mut t.tx, collection, strict)?.info))
    }

    pub fn get(&self, q: &GetQuery) -> Result<Rows> {
        exec::get(&self.store.read(), q, &self.limits())
    }

    pub fn execute(&self, s: &Statement) -> Result<Outcome> {
        match s {
            Statement::Get(q) => self.get(q).map(Outcome::Records),
            Statement::Count { collection, filter } => exec::count(
                &self.store.read(),
                collection,
                filter.as_ref(),
                &self.limits(),
            )
            .map(Outcome::Count),
            _ => self.transaction(|t| t.execute(s)),
        }
    }

    /// Parses EasyQuery and settles the collection name, without running it.
    pub fn prepare(&self, text: &str, params: &Params) -> Result<Statement> {
        let mut s = parser::parse(text, params)?;
        exec::settle_name(&self.store.read(), &mut s)?;
        Ok(s)
    }

    /// Runs one EasyQuery sentence. Adding to a collection that does not exist creates it.
    pub fn query(&self, text: &str, params: &Params) -> Result<Outcome> {
        let s = self.prepare(text, params)?;
        if s.is_write() {
            self.transaction(|t| t.execute_creating(&s))
        } else {
            self.execute(&s)
        }
    }

    /// Writes a consistent copy to one file. Reads continue; commits wait until it is done.
    pub fn backup(&self, path: impl AsRef<Path>) -> Result<()> {
        self.store.read_long(|r| r.copy_to(path.as_ref()))
    }

    /// Replaces everything with a backup, atomically. The backup is fully checked first.
    pub fn restore(&self, path: impl AsRef<Path>) -> Result<CheckReport> {
        let mut tx = self.store.write()?;
        tx.replace_with(path.as_ref())?;
        let report = check::run(&tx).map_err(|e| {
            Error::new(
                ErrorCode::Corrupt,
                format!("The backup is damaged: {}", e.message),
            )
            .hint("Nothing was changed")
        })?;
        tx.commit()?;
        Ok(report)
    }

    /// Checks everything. Reads continue; commits wait until it is done.
    pub fn check(&self) -> Result<CheckReport> {
        self.store.read_long(|r| check::run(r))
    }

    /// Moves logged changes into the data file. This also happens automatically.
    pub fn checkpoint(&self) -> Result<()> {
        self.store.checkpoint()
    }

    pub fn stats(&self) -> Result<Stats> {
        let wal_bytes = self.store.wal_bytes();
        let r = self.store.read();
        let (h, list) = (r.header(), catalog::list(&r)?);
        Ok(Stats {
            collections: list.len(),
            records: list.iter().map(|c| c.info.records).sum(),
            data_bytes: u64::from(h.page_count) * PAGE_SIZE as u64,
            free_bytes: u64::from(h.free_count) * PAGE_SIZE as u64,
            wal_bytes,
            commits: self.store.commits.load(Ordering::Relaxed),
            checkpoints: self.store.checkpoints.load(Ordering::Relaxed),
            recovered: self.store.recovered,
            writes_stopped: self.store.writes_stopped(),
        })
    }
}

impl Transaction<'_> {
    pub fn create_collection(&mut self, def: &CollectionDef) -> Result<CollectionInfo> {
        let r = catalog::create(&mut self.tx, def).map(|c| c.info);
        self.note(r)
    }

    /// Reads inside a transaction see its own earlier changes.
    pub fn execute(&mut self, s: &Statement) -> Result<Outcome> {
        match s {
            Statement::Get(q) => exec::get(&self.tx, q, &self.limits).map(Outcome::Records),
            Statement::Count { collection, filter } => {
                exec::count(&self.tx, collection, filter.as_ref(), &self.limits).map(Outcome::Count)
            }
            _ => {
                let r = exec::write(&mut self.tx, s);
                self.note(r)
            }
        }
    }

    fn note<T>(&mut self, r: Result<T>) -> Result<T> {
        if let Err(e) = &r {
            self.failed.get_or_insert_with(|| e.clone());
        }
        r
    }

    /// Like `execute`, but an add creates its collection when it does not exist yet.
    pub fn execute_creating(&mut self, s: &Statement) -> Result<Outcome> {
        let r = exec::create_if_missing(&mut self.tx, s);
        self.note(r)?;
        self.execute(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    /// Backups and checks use `read_long`. A commit that arrived during one used to queue for the
    /// lock that readers need, and every read after it waited for the whole backup.
    #[test]
    fn reads_continue_while_a_backup_runs_and_a_commit_waits() {
        let dir = tempfile::tempdir().unwrap();
        let db = &Database::open(dir.path()).unwrap();
        db.query("add item with n 1", &Params::new()).unwrap();
        std::thread::scope(|s| {
            let (tx, rx) = channel();
            db.store
                .read_long(|_| {
                    s.spawn(|| db.query("add item with n 2", &Params::new()).unwrap());
                    std::thread::sleep(Duration::from_millis(100));
                    s.spawn(move || tx.send(db.collections().unwrap()[0].records));
                    // The commit is still waiting, and the read did not wait for it.
                    assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(1));
                    Ok(())
                })
                .unwrap();
        });
        assert_eq!(db.collections().unwrap()[0].records, 2);
    }
}
