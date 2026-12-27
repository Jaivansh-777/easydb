//! The real binary: output, exit codes, and working with or without a running server.
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_easydb"))
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}
fn ok(dir: &Path, args: &[&str]) -> String {
    let o = run(dir, args);
    assert!(o.status.success(), "{args:?}: {}", text(&o));
    text(&o)
}
fn fails(dir: &Path, args: &[&str], part: &str) {
    let o = run(dir, args);
    assert_eq!(o.status.code(), Some(1), "{args:?}: {}", text(&o));
    assert!(text(&o).contains(part), "{args:?}: {}", text(&o));
}

/// Free ports, so tests can run next to each other and next to a real EasyDB.
fn setup() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    assert!(ok(dir.path(), &["init"]).contains("edb_"));
    let f = dir.path().join("easydb.json");
    let c = std::fs::read_to_string(&f)
        .unwrap()
        .replace("8081", "0")
        .replace("8080", "0");
    std::fs::write(f, c).unwrap();
    dir
}

#[test]
fn without_a_server() {
    let dir = tempfile::tempdir().unwrap();
    fails(dir.path(), &["status"], "easydb init");
    let dir = setup();
    let d = dir.path();
    fails(d, &["init"], "already exists");
    fails(d, &["stop"], "not running");
    assert!(ok(d, &["collections"]).contains("No collections yet"));
    ok(
        d,
        &[
            "query",
            "add customer with name \"Rahul\" and city \"Sirsa\"",
        ],
    );
    ok(d, &["query", "add customer with name \"A\u{1b}[2J\""]);
    let shown = ok(d, &["query", "show all customers"]);
    assert!(
        shown.contains("Rahul") && shown.contains("2 records") && !shown.contains('\u{1b}'),
        "{shown}"
    );
    fails(d, &["status"], "not running");
    fails(
        d,
        &["query", "show customers where city is Sirsa"],
        "                             ^^^^^",
    );
    fails(d, &["query", "delete customers"], "every record");

    ok(d, &["backup", "copy.easydb"]);
    #[cfg(unix)]
    for f in ["copy.easydb", "easydb-data/data.edb", "easydb-data/wal.log"] {
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(d.join(f)).unwrap().permissions(),
        );
        assert_eq!(mode & 0o077, 0, "{f} must be private");
    }
    fails(d, &["backup", "copy.easydb"], "already exists");
    ok(d, &["query", "delete all customers"]);
    fails(d, &["restore", "copy.easydb"], "--yes");
    assert!(ok(d, &["restore", "copy.easydb", "--yes"]).contains("Records: 2"));
    assert_eq!(ok(d, &["query", "count customers"]).trim(), "2");
    assert!(ok(d, &["check"]).contains("No problems found"));

    let made = ok(
        d,
        &["keys", "create", "site", "--allow", "customers:read,create"],
    );
    let id = made
        .split("edb_")
        .nth(1)
        .unwrap()
        .split('_')
        .next()
        .unwrap()
        .to_string();
    assert!(ok(d, &["keys", "list"]).contains("customers:read,create"));
    ok(d, &["keys", "revoke", &id]);
    fails(d, &["keys", "revoke", &id], "no API key");
    assert_eq!(run(d, &["keys", "create", "x"]).status.code(), Some(2));

    let c = std::fs::read_to_string(d.join("easydb.json"))
        .unwrap()
        .replace("cacheMb", "cachMb");
    std::fs::write(d.join("easydb.json"), c).unwrap();
    fails(d, &["status"], "cachMb");
}

#[test]
fn with_a_server() {
    let dir = setup();
    let d = dir.path();
    struct Stop<'a>(&'a Path);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            run(self.0, &["stop"]);
        }
    }
    let _stop = Stop(d);
    assert!(ok(d, &["start", "--background"]).contains("EasyDB is running"));
    fails(d, &["start"], "already running");
    ok(d, &["query", "add order with total 5"]);
    assert!(ok(d, &["status"]).contains("Records      1"));
    ok(d, &["backup", "b.easydb"]);
    ok(d, &["query", "delete all orders"]);
    ok(d, &["restore", "b.easydb", "--yes"]);
    assert!(ok(d, &["stop"]).contains("stopped"));
    assert_eq!(ok(d, &["query", "count orders"]).trim(), "1");
    // A crash leaves server.json behind. The next command must not be fooled by it.
    std::fs::write(
        d.join("easydb-data/server.json"),
        r#"{"api":"http://localhost:9","dashboard":"","token":"x"}"#,
    )
    .unwrap();
    assert_eq!(ok(d, &["query", "count orders"]).trim(), "1");
}

/// A file size limit makes the operating system refuse writes, like a full disk does.
#[cfg(unix)]
#[test]
fn a_full_disk_stops_writes_and_loses_nothing() {
    let dir = setup();
    let d = dir.path();
    let queries: String = (0..400)
        .map(|i| format!("add item with n {i} and pad \"{}\"\n", "x".repeat(900)))
        .collect();
    std::fs::write(d.join("queries"), queries).unwrap();
    // Units are 512 or 1024 bytes depending on the shell. Both are smaller than the log needs.
    let script = format!(
        "trap '' XFSZ; ulimit -f 1500; {} shell < queries",
        env!("CARGO_BIN_EXE_easydb")
    );
    let o = Command::new("sh")
        .args(["-c", &script])
        .current_dir(d)
        .output()
        .unwrap();
    assert!(!o.status.success());
    let all = text(&o);
    let saved = all.matches("Added 1 record").count();
    assert!(saved > 10 && saved < 400, "{saved}");
    assert!(all.contains("A disk error stopped all writes"), "{all}");
    ok(d, &["check"]);
    assert_eq!(
        ok(d, &["query", "count items"]).trim(),
        saved.to_string(),
        "every confirmed record survives, and nothing else"
    );
    ok(d, &["query", "add item with n 1000"]);
}

#[test]
fn open_creates_starts_and_signs_in() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fails(d, &["open"], "easydb open shop");
    let link = |name: &str| {
        let out = ok(d, &["open", name, "--no-browser"]);
        let at = out.find("http").unwrap();
        out[at..]
            .split("#code=")
            .map(|s| s.trim().to_string())
            .collect::<Vec<_>>()
    };
    struct Stop<'a>(&'a Path);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            run(&self.0.join("shop"), &["stop"]);
            run(&self.0.join("gym"), &["stop"]);
        }
    }
    let _stop = Stop(d);
    let (shop, gym) = (link("shop"), link("gym"));
    assert_ne!(shop[0], gym[0], "two databases can run side by side");
    assert_eq!(shop[1].len(), 64);
    ok(&d.join("shop"), &["query", "add order with total 5"]);
    let again = link("shop");
    assert_eq!(again[0], shop[0], "opening again keeps the running server");
    assert_ne!(again[1], shop[1]);
    assert_eq!(ok(&d.join("shop"), &["query", "count orders"]).trim(), "1");
}

/// Anyone who fills in a form decides what is stored, but not what an admin's terminal does.
#[test]
fn stored_text_cannot_control_the_terminal() {
    let dir = setup();
    let d = dir.path();
    ok(
        d,
        &[
            "query",
            "add lead with name \"\u{1b}[2J\u{1b}]0;x\u{7}evil\u{9b}31m\"",
        ],
    );
    let out = ok(d, &["query", "show leads"]);
    assert!(out.contains("evil"), "{out}");
    let bad = |c: char| c.is_control() && c != '\n';
    assert!(!out.contains(bad), "{out:?}");
}
