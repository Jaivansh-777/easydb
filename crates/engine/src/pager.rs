//! Pages, the write-ahead log, the page cache and page-level transactions.
//!
//! Commit protocol: a write transaction collects changed pages in memory. Commit appends all of
//! them to the log as one checksummed batch, calls fsync, and only then makes them visible.
//! A checkpoint later copies logged pages into the data file, syncs it, and empties the log.
//! Because the log holds whole pages, a half-written page in the data file is always repaired.

use crate::btree;
use crate::error::{Error, ErrorCode, Result};
use parking_lot::{Mutex, MutexGuard, RwLock, RwLockReadGuard};
use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub const PAGE_SIZE: usize = 8192;
pub const PAGE_HEADER: usize = 16;
pub type PageId = u32;
pub type PageBuf = [u8; PAGE_SIZE];
pub type Page = Arc<PageBuf>;

pub const T_META: u8 = 9;
pub const T_LEAF: u8 = 1;
pub const T_INTERNAL: u8 = 2;
pub const T_OVERFLOW: u8 = 3;
pub const T_FREE: u8 = 4;

/// The catalog tree always starts at page 1.
pub const CATALOG_ROOT: PageId = 1;

const DATA_MAGIC: &[u8; 8] = b"EASYDB\x00\x01";
const WAL_MAGIC: &[u8; 8] = b"EASYWAL\x01";
const BATCH_MAGIC: u32 = 0xEA5D_B001;
const WAL_HEADER: u64 = 20;
const BATCH_HEADER: usize = 24;
const CACHE_SHARDS: usize = 16;

pub fn get_u16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
pub fn get_u32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn get_u64(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}
pub fn put_u16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}
pub fn put_u32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}
fn put_u64(b: &mut [u8], at: usize, v: u64) {
    b[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

#[cfg(unix)]
fn read_at(f: &File, buf: &mut [u8], off: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(f, buf, off)
}
#[cfg(unix)]
fn write_at(f: &File, buf: &[u8], off: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, buf, off)
}
#[cfg(windows)]
fn read_at(f: &File, mut buf: &mut [u8], mut off: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_read(f, buf, off)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        buf = &mut buf[n..];
        off += n as u64;
    }
    Ok(())
}
#[cfg(windows)]
fn write_at(f: &File, mut buf: &[u8], mut off: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_write(f, buf, off)?;
        buf = &buf[n..];
        off += n as u64;
    }
    Ok(())
}

/// One change to a file on disk, reported just before it happens.
#[doc(hidden)]
#[derive(Debug)]
pub enum DiskOp<'a> {
    Write {
        file: &'static str,
        at: u64,
        bytes: &'a [u8],
    },
    SetLen {
        file: &'static str,
        len: u64,
    },
    Sync {
        file: &'static str,
    },
}

/// Lets tests record what reaches the disk, or make a step fail by returning an error.
#[doc(hidden)]
pub type DiskHook = fn(&DiskOp<'_>) -> std::io::Result<()>;

/// A database file. Every change to it goes through these three calls.
struct DiskFile {
    file: File,
    name: &'static str,
    hook: Option<DiskHook>,
}

impl DiskFile {
    fn tell(&self, op: &DiskOp<'_>) -> std::io::Result<()> {
        self.hook.map_or(Ok(()), |h| h(op))
    }
    fn write_at(&self, bytes: &[u8], at: u64) -> std::io::Result<()> {
        let file = self.name;
        self.tell(&DiskOp::Write { file, at, bytes })?;
        write_at(&self.file, bytes, at)
    }
    fn set_len(&self, len: u64) -> std::io::Result<()> {
        let file = self.name;
        self.tell(&DiskOp::SetLen { file, len })?;
        self.file.set_len(len)
    }
    /// fdatasync also makes a new file length durable, which is all these files need.
    fn sync(&self) -> std::io::Result<()> {
        self.tell(&DiskOp::Sync { file: self.name })?;
        self.file.sync_data()
    }
}

/// Creates a folder and makes it, and any new parent, survive a power cut.
fn create_dir_durably(dir: &Path) -> Result<()> {
    let missing: Vec<_> = dir.ancestors().take_while(|d| !d.exists()).collect();
    std::fs::create_dir_all(dir)?;
    for d in missing.iter().rev() {
        match d.parent() {
            Some(p) if !p.as_os_str().is_empty() => sync_dir(p)?,
            Some(_) => sync_dir(Path::new("."))?,
            None => {}
        }
    }
    Ok(())
}

/// Makes file creation and renames durable. Windows has no equivalent call.
pub fn sync_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn stamp(p: &mut PageBuf) {
    let crc = crc32fast::hash(&p[4..]);
    put_u32(p, 0, crc);
}
fn verify(p: &PageBuf, id: PageId) -> Result<()> {
    if get_u32(p, 0) == crc32fast::hash(&p[4..]) {
        Ok(())
    } else {
        Err(Error::corrupt(format!(
            "Page {id} in the data file is damaged (checksum mismatch)"
        ))
        .hint("Restore from your latest backup"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Header {
    pub page_count: u32,
    pub free_head: PageId,
    pub free_count: u32,
    pub txid: u64,
    /// The id of the log that belongs to this data file. Zero in backups, which have no log,
    /// and in files written before this field existed.
    pub log_id: u64,
}

impl Header {
    fn to_page(self) -> PageBuf {
        let mut p = [0; PAGE_SIZE];
        p[4] = T_META;
        p[16..24].copy_from_slice(DATA_MAGIC);
        put_u32(&mut p, 24, PAGE_SIZE as u32);
        put_u32(&mut p, 28, self.page_count);
        put_u32(&mut p, 32, self.free_head);
        put_u32(&mut p, 36, self.free_count);
        put_u64(&mut p, 40, self.txid);
        put_u64(&mut p, 48, self.log_id);
        stamp(&mut p);
        p
    }
    fn from_page(p: &PageBuf) -> Result<Header> {
        if &p[16..24] != DATA_MAGIC {
            return Err(Error::corrupt(
                "This is not an EasyDB data file, or it uses a different format version",
            ));
        }
        verify(p, 0)?;
        if get_u32(p, 24) as usize != PAGE_SIZE {
            return Err(Error::corrupt(
                "The data file uses an unsupported page size",
            ));
        }
        Ok(Header {
            page_count: get_u32(p, 28),
            free_head: get_u32(p, 32),
            free_count: get_u32(p, 36),
            txid: get_u64(p, 40),
            log_id: get_u64(p, 48),
        })
    }
}

/// Second-chance (CLOCK) cache of pages that match the data file.
#[derive(Default)]
struct CacheShard {
    map: HashMap<PageId, usize>,
    slots: Vec<(PageId, Page, bool)>,
    hand: usize,
}

impl CacheShard {
    fn get(&mut self, id: PageId) -> Option<Page> {
        let slot = &mut self.slots[*self.map.get(&id)?];
        slot.2 = true;
        Some(slot.1.clone())
    }
    fn put(&mut self, id: PageId, page: Page, cap: usize) {
        if let Some(&i) = self.map.get(&id) {
            self.slots[i].1 = page;
        } else if self.slots.len() < cap {
            self.map.insert(id, self.slots.len());
            self.slots.push((id, page, false));
        } else {
            while std::mem::take(&mut self.slots[self.hand].2) {
                self.hand = (self.hand + 1) % self.slots.len();
            }
            self.map.remove(&self.slots[self.hand].0);
            self.map.insert(id, self.hand);
            self.slots[self.hand] = (id, page, false);
            self.hand = (self.hand + 1) % self.slots.len();
        }
    }
}

struct State {
    header: Header,
    /// Committed pages that are in the log but not yet in the data file.
    logged: HashMap<PageId, Page>,
}

struct Writer {
    wal: DiskFile,
    salt: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct StoreOptions {
    pub cache_pages: usize,
    pub checkpoint_pages: usize,
    pub sync: bool,
    pub hook: Option<DiskHook>,
}

pub struct Store {
    file: DiskFile,
    state: RwLock<State>,
    writer: Mutex<Writer>,
    cache: Vec<Mutex<CacheShard>>,
    opts: StoreOptions,
    failed: AtomicBool,
    /// Changed only while the writer is locked.
    wal_len: AtomicU64,
    pub commits: AtomicU64,
    pub checkpoints: AtomicU64,
    /// Number of batches replayed from the log when this store was opened.
    pub recovered: u64,
    lock: File,
}

impl Drop for Store {
    /// Closing the file is not enough: a child process being started at this moment holds a
    /// copy of it, which would keep the lock until that process has finished starting.
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}

pub trait Pages {
    fn page(&self, id: PageId) -> Result<Page>;
    fn header(&self) -> Header;
}

pub trait PagesMut: Pages {
    fn put(&mut self, id: PageId, page: PageBuf);
    fn alloc(&mut self) -> Result<PageId>;
    fn free(&mut self, id: PageId) -> Result<()>;
}

fn data_path(dir: &Path) -> PathBuf {
    dir.join("data.edb")
}

/// Options for files that hold data: only the current user may read them.
pub fn private_file() -> OpenOptions {
    let mut o = OpenOptions::new();
    o.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o
}

/// Writes a complete file next to `path`, syncs it, then renames it into place.
pub fn write_atomically(
    path: &Path,
    fill: impl FnOnce(&mut std::io::BufWriter<File>) -> Result<()>,
) -> Result<()> {
    let mut name = path
        .file_name()
        .ok_or_else(|| Error::new(ErrorCode::BadRequest, "That path has no file name"))?
        .to_os_string();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    let run = || -> Result<()> {
        let mut w = std::io::BufWriter::new(private_file().create(true).truncate(true).open(&tmp)?);
        fill(&mut w)?;
        let f = w.into_inner().map_err(|e| e.into_error())?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        match path.parent() {
            Some(d) if !d.as_os_str().is_empty() => sync_dir(d),
            _ => sync_dir(Path::new(".")),
        }
    };
    run().inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

fn random_id() -> Result<u64> {
    let mut b = [0; 8];
    getrandom::fill(&mut b)
        .map_err(|e| Error::new(ErrorCode::Io, format!("No system randomness: {e}")))?;
    Ok(u64::from_le_bytes(b).max(1))
}

fn mixed() -> Error {
    Error::corrupt("data.edb and wal.log do not belong together")
        .hint("Copy or move both files at the same time, or restore from a backup")
}

struct Batch {
    txid: u64,
    end: usize,
}

/// Checks one log batch starting at `at`. Returns nothing if it is incomplete or damaged.
fn parse_batch(b: &[u8], at: usize, salt: u64) -> Option<Batch> {
    let head = b.get(at..at + BATCH_HEADER)?;
    if get_u32(head, 0) != BATCH_MAGIC || get_u64(head, 12) != salt {
        return None;
    }
    let body = (get_u32(head, 20) as usize).checked_mul(PAGE_SIZE + 4)?;
    let crc_at = at.checked_add(BATCH_HEADER)?.checked_add(body)?;
    let crc = b.get(crc_at..crc_at + 4)?;
    (crc32fast::hash(&b[at..crc_at]) == get_u32(crc, 0)).then(|| Batch {
        txid: get_u64(head, 4),
        end: crc_at + 4,
    })
}

impl Store {
    pub fn open(dir: &Path, opts: StoreOptions) -> Result<Store> {
        create_dir_durably(dir)?;
        let lock = private_file()
            .create(true)
            .truncate(false)
            .open(dir.join("lock"))?;
        lock.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => Error::new(
                ErrorCode::Locked,
                format!(
                    "The database in {} is already open in another process",
                    dir.display()
                ),
            )
            .hint("Stop the other EasyDB server first: easydb stop"),
            TryLockError::Error(e) => e.into(),
        })?;

        let path = data_path(dir);
        let wal_path = dir.join("wal.log");
        if !path.exists() {
            if std::fs::metadata(&wal_path).is_ok_and(|m| m.len() > WAL_HEADER) {
                return Err(
                    Error::corrupt("data.edb is missing but wal.log still has data in it")
                        .hint("Put data.edb back, or restore from a backup"),
                );
            }
            let log_id = random_id()?;
            write_atomically(&path, |w| {
                let header = Header {
                    log_id,
                    page_count: 2,
                    free_head: 0,
                    free_count: 0,
                    txid: 0,
                };
                w.write_all(&header.to_page())?;
                let mut root = [0; PAGE_SIZE];
                root[4] = T_LEAF;
                stamp(&mut root);
                w.write_all(&root)?;
                Ok(())
            })?;
        }
        let file = OpenOptions::new().read(true).write(true).open(&path)?;
        // A torn checkpoint may have left this page unreadable; the log then has a good copy.
        let mut first = [0; PAGE_SIZE];
        let on_disk = read_at(&file, &mut first, 0)
            .map_err(|_| Error::corrupt("The data file is too short to be an EasyDB database"))
            .and_then(|()| Header::from_page(&first));
        let wal = private_file()
            .create(true)
            .truncate(false)
            .read(true)
            .open(&wal_path)?;

        let mut bytes = vec![0; wal.metadata()?.len() as usize];
        read_at(&wal, &mut bytes, 0)?;
        let wal = DiskFile {
            file: wal,
            name: "wal.log",
            hook: opts.hook,
        };
        let header_ok = bytes.len() >= WAL_HEADER as usize
            && &bytes[..8] == WAL_MAGIC
            && get_u32(&bytes, 16) == crc32fast::hash(&bytes[..16]);
        let mut logged = HashMap::new();
        let mut recovered = 0;
        let salt;
        if header_ok {
            salt = get_u64(&bytes, 8);
            let mut at = WAL_HEADER as usize;
            let mut last: Option<u64> = None;
            let mut start = None;
            while let Some(batch) = parse_batch(&bytes, at, salt) {
                if last.is_some_and(|t| batch.txid != t + 1) {
                    return Err(Error::corrupt("The write-ahead log is out of order")
                        .hint("Restore from your latest backup"));
                }
                let mut p = at + BATCH_HEADER;
                while p < batch.end - 4 {
                    let page: PageBuf = bytes[p + 4..p + 4 + PAGE_SIZE].try_into().unwrap();
                    let id = get_u32(&bytes, p);
                    if id != 0 {
                        btree::validate(&page, id)?;
                    }
                    logged.insert(id, Arc::new(page));
                    p += PAGE_SIZE + 4;
                }
                last = Some(batch.txid);
                start.get_or_insert(batch.txid);
                recovered += 1;
                at = batch.end;
            }
            // A new batch is only written after the previous one is synced. So a good batch after
            // a bad one means committed data was damaged, not that a write was interrupted.
            let magic = BATCH_MAGIC.to_le_bytes();
            let mut scan = at + 1;
            while let Some(i) = bytes
                .get(scan..)
                .and_then(|t| t.windows(4).position(|w| w == magic))
            {
                if parse_batch(&bytes, scan + i, salt).is_some() {
                    return Err(Error::corrupt("The write-ahead log is damaged in the middle, so committed changes are unreadable")
                        .hint("Restore from your latest backup"));
                }
                scan += i + 1;
            }
            // Between two checkpoints the data file is never older than the log's first commit
            // and never newer than its last one.
            if let (Ok(h), Some(first), Some(last)) = (&on_disk, start, last)
                && (h.txid.saturating_add(1) < first || h.txid > last)
            {
                return Err(mixed());
            }
        } else {
            if bytes.len() > WAL_HEADER as usize {
                return Err(Error::corrupt("The write-ahead log has a damaged header")
                    .hint("Restore from your latest backup"));
            }
            // The log is created before the first commit and is never removed after that.
            let h = on_disk.clone()?;
            if h.log_id != 0 && h.txid != 0 {
                return Err(Error::corrupt(
                    "wal.log is missing or empty, and it may have held the latest changes",
                )
                .hint("Put back the wal.log that belongs to data.edb, or restore from a backup"));
            }
            salt = if h.log_id == 0 {
                random_id()?
            } else {
                h.log_id
            };
            let mut head = [0; WAL_HEADER as usize];
            head[..8].copy_from_slice(WAL_MAGIC);
            put_u64(&mut head, 8, salt);
            let crc = crc32fast::hash(&head[..16]);
            put_u32(&mut head, 16, crc);
            wal.write_at(&head, 0)?;
            wal.sync()?;
            sync_dir(dir)?;
        }

        let mut header = match logged.get(&0) {
            Some(p) => Header::from_page(p)?,
            None => on_disk.clone()?,
        };
        for h in on_disk.iter().chain([&header]) {
            if h.log_id != 0 && h.log_id != salt {
                return Err(mixed());
            }
        }
        header.log_id = salt;
        let whole = (file.metadata()?.len() / PAGE_SIZE as u64).min(u32::MAX.into()) as u32;
        if (whole..header.page_count).any(|id| !logged.contains_key(&id)) {
            return Err(Error::corrupt(
                "The data file has been cut short, so some data is missing",
            )
            .hint("Restore from your latest backup"));
        }
        let file = DiskFile {
            file,
            name: "data.edb",
            hook: opts.hook,
        };
        let store = Store {
            file,
            state: RwLock::new(State { header, logged }),
            writer: Mutex::new(Writer { wal, salt }),
            wal_len: AtomicU64::new(WAL_HEADER),
            cache: (0..CACHE_SHARDS).map(|_| Mutex::default()).collect(),
            opts,
            failed: AtomicBool::new(false),
            commits: AtomicU64::new(0),
            checkpoints: AtomicU64::new(0),
            recovered,
            lock,
        };
        // Moves recovered pages into the data file and drops any interrupted batch.
        store.checkpoint_locked(&mut store.writer.lock())?;
        Ok(store)
    }

    fn load(&self, state: &State, id: PageId) -> Result<Page> {
        if let Some(p) = state.logged.get(&id) {
            return Ok(p.clone());
        }
        if id >= state.header.page_count {
            return Err(Error::corrupt(format!(
                "Page {id} is outside the data file"
            )));
        }
        let shard = &self.cache[id as usize % CACHE_SHARDS];
        if let Some(p) = shard.lock().get(id) {
            return Ok(p);
        }
        let mut buf = [0; PAGE_SIZE];
        read_at(&self.file.file, &mut buf, u64::from(id) * PAGE_SIZE as u64).map_err(|e| {
            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                Error::corrupt(format!("Page {id} is missing from the data file"))
                    .hint("Restore from your latest backup")
            } else {
                e.into()
            }
        })?;
        verify(&buf, id)?;
        btree::validate(&buf, id)?;
        let page = Arc::new(buf);
        shard.lock().put(
            id,
            page.clone(),
            (self.opts.cache_pages / CACHE_SHARDS).max(4),
        );
        Ok(page)
    }

    /// Waits for the writer to publish, then sees one unchanging committed state.
    pub fn read(&self) -> ReadTxn<'_> {
        ReadTxn {
            store: self,
            state: self.state.read(),
        }
    }

    /// Runs a long read. Commits wait before they start instead of queueing for the state lock,
    /// because a queued commit would also hold up every new reader.
    pub fn read_long<T>(&self, f: impl FnOnce(&ReadTxn<'_>) -> Result<T>) -> Result<T> {
        let _commits_wait = self.writer.lock();
        f(&self.read())
    }

    /// Only one write transaction exists at a time; others wait here.
    pub fn write(&self) -> Result<WriteTxn<'_>> {
        let writer = self.writer.lock();
        self.check_writable()?;
        let header = self.state.read().header;
        Ok(WriteTxn {
            store: self,
            writer,
            header,
            dirty: HashMap::new(),
        })
    }

    pub fn writes_stopped(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }

    fn check_writable(&self) -> Result<()> {
        if self.writes_stopped() {
            return Err(Error::new(
                ErrorCode::WritesStopped,
                "A disk error stopped all writes to protect your data",
            )
            .hint("Check the disk, then restart EasyDB"));
        }
        Ok(())
    }

    fn stop_writes<T>(&self, r: std::io::Result<T>) -> Result<T> {
        r.map_err(|e| {
            self.failed.store(true, Ordering::Release);
            e.into()
        })
    }

    pub fn checkpoint(&self) -> Result<()> {
        let mut w = self.writer.lock();
        self.check_writable()?;
        self.checkpoint_locked(&mut w)
    }

    fn checkpoint_locked(&self, w: &mut Writer) -> Result<()> {
        {
            // Readers keep using the logged copies while the data file is being written.
            let state = self.state.read();
            if !state.logged.is_empty() {
                let mut ids: Vec<_> = state.logged.keys().copied().collect();
                ids.sort_unstable();
                for id in ids {
                    self.stop_writes(
                        self.file
                            .write_at(&state.logged[&id][..], u64::from(id) * PAGE_SIZE as u64),
                    )?;
                }
                if self.opts.sync {
                    self.stop_writes(self.file.sync())?;
                }
                self.checkpoints.fetch_add(1, Ordering::Relaxed);
            }
        }
        {
            let mut state = self.state.write();
            for (id, page) in state.logged.drain() {
                self.cache[id as usize % CACHE_SHARDS].lock().put(
                    id,
                    page,
                    (self.opts.cache_pages / CACHE_SHARDS).max(4),
                );
            }
        }
        self.stop_writes(w.wal.set_len(WAL_HEADER))?;
        if self.opts.sync {
            self.stop_writes(w.wal.sync())?;
        }
        self.wal_len.store(WAL_HEADER, Ordering::Release);
        Ok(())
    }

    pub fn wal_bytes(&self) -> u64 {
        self.wal_len.load(Ordering::Acquire)
    }
}

pub struct ReadTxn<'a> {
    store: &'a Store,
    state: RwLockReadGuard<'a, State>,
}

impl Pages for ReadTxn<'_> {
    fn page(&self, id: PageId) -> Result<Page> {
        self.store.load(&self.state, id)
    }
    fn header(&self) -> Header {
        self.state.header
    }
}

impl ReadTxn<'_> {
    /// Writes a complete, consistent copy of the database as one data file.
    pub fn copy_to(&self, path: &Path) -> Result<()> {
        write_atomically(path, |w| {
            let header = Header {
                log_id: 0,
                ..self.state.header
            };
            w.write_all(&header.to_page())?;
            for id in 1..self.state.header.page_count {
                w.write_all(&self.page(id)?[..])?;
            }
            Ok(())
        })
    }
}

/// Dropping it without `commit` rolls everything back.
pub struct WriteTxn<'a> {
    store: &'a Store,
    writer: MutexGuard<'a, Writer>,
    header: Header,
    dirty: HashMap<PageId, Page>,
}

impl Pages for WriteTxn<'_> {
    fn page(&self, id: PageId) -> Result<Page> {
        if let Some(p) = self.dirty.get(&id) {
            return Ok(p.clone());
        }
        // A restored file must not reach pages of the database it replaces.
        if id >= self.header.page_count {
            return Err(Error::corrupt(format!(
                "Page {id} is outside the data file"
            )));
        }
        // Only this transaction can publish, so the committed state cannot change underneath it.
        self.store.load(&self.store.state.read(), id)
    }
    fn header(&self) -> Header {
        self.header
    }
}

impl PagesMut for WriteTxn<'_> {
    fn put(&mut self, id: PageId, page: PageBuf) {
        self.dirty.insert(id, Arc::new(page));
    }
    fn alloc(&mut self) -> Result<PageId> {
        let id = self.header.free_head;
        if id != 0 {
            let p = self.page(id)?;
            if p[4] != T_FREE {
                return Err(Error::corrupt(format!(
                    "Page {id} is on the free list but is in use"
                )));
            }
            self.header.free_head = get_u32(&p[..], 8);
            self.header.free_count -= 1;
            return Ok(id);
        }
        let id = self.header.page_count;
        self.header.page_count = id.checked_add(1).ok_or_else(|| {
            Error::new(
                ErrorCode::TooLarge,
                "The database has reached its maximum size",
            )
        })?;
        Ok(id)
    }
    fn free(&mut self, id: PageId) -> Result<()> {
        let mut p = [0; PAGE_SIZE];
        p[4] = T_FREE;
        put_u32(&mut p, 8, self.header.free_head);
        self.put(id, p);
        self.header.free_head = id;
        self.header.free_count += 1;
        Ok(())
    }
}

impl WriteTxn<'_> {
    /// Replaces the whole database with the pages of a backup file.
    pub fn replace_with(&mut self, path: &Path) -> Result<()> {
        let bytes = std::fs::read(path)?;
        let bad = || {
            Error::corrupt(format!(
                "{} is not a complete EasyDB backup",
                path.display()
            ))
        };
        let (pages, rest) = bytes.as_chunks::<PAGE_SIZE>();
        let header = Header::from_page(pages.first().ok_or_else(bad)?)?;
        if !rest.is_empty() || pages.len() != header.page_count as usize {
            return Err(bad());
        }
        self.dirty.clear();
        for (id, page) in pages.iter().enumerate().skip(1) {
            verify(page, id as PageId)?;
            btree::validate(page, id as PageId)?;
            self.dirty.insert(id as PageId, Arc::new(*page));
        }
        self.header = Header {
            txid: self.header.txid,
            log_id: self.header.log_id,
            ..header
        };
        Ok(())
    }

    pub fn commit(mut self) -> Result<()> {
        if self.dirty.is_empty() {
            return Ok(());
        }
        self.header.txid += 1;
        let head = self.header.to_page();
        self.put(0, head);
        let mut buf = Vec::with_capacity(BATCH_HEADER + self.dirty.len() * (PAGE_SIZE + 4) + 4);
        buf.extend(BATCH_MAGIC.to_le_bytes());
        buf.extend(self.header.txid.to_le_bytes());
        buf.extend(self.writer.salt.to_le_bytes());
        buf.extend((self.dirty.len() as u32).to_le_bytes());
        for (id, page) in &mut self.dirty {
            let page = Arc::make_mut(page);
            stamp(page);
            buf.extend(id.to_le_bytes());
            buf.extend_from_slice(page);
        }
        buf.extend(crc32fast::hash(&buf).to_le_bytes());

        let store = self.store;
        // After a failed write or fsync nobody knows what reached the disk, so writes stop here.
        let at = store.wal_bytes();
        store.stop_writes(self.writer.wal.write_at(&buf, at))?;
        if store.opts.sync {
            store.stop_writes(self.writer.wal.sync())?;
        }
        let wal_len = at + buf.len() as u64;
        store.wal_len.store(wal_len, Ordering::Release);
        let logged = {
            let mut state = store.state.write();
            state.header = self.header;
            state.logged.extend(self.dirty.drain());
            state.logged.len()
        };
        store.commits.fetch_add(1, Ordering::Relaxed);
        let wal_limit = (store.opts.checkpoint_pages * PAGE_SIZE * 4) as u64;
        if logged >= store.opts.checkpoint_pages || wal_len >= wal_limit {
            // The commit is already durable. A checkpoint failure only stops later writes.
            let _ = store.checkpoint_locked(&mut self.writer);
        }
        Ok(())
    }
}
