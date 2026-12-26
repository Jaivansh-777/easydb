//! Embeds the exported dashboard (dashboard/out) into the binary, when it has been built.
use std::fmt::Write;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out)
        } else {
            out.push(p)
        }
    }
}

fn main() {
    let root = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../dashboard/out");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = vec![];
    if root.join("index.html").exists() {
        walk(&root, &mut files);
        files.sort();
    }
    let mut code = String::from("pub static ASSETS: &[(&str, &[u8])] = &[\n");
    for f in files {
        let name = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        writeln!(
            code,
            "({name:?}, include_bytes!({:?})),",
            f.canonicalize().unwrap()
        )
        .unwrap();
    }
    code.push_str("];\n");
    std::fs::write(
        Path::new(&std::env::var("OUT_DIR").unwrap()).join("assets.rs"),
        code,
    )
    .unwrap();
}
