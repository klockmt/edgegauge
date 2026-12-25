//! Lists every file of `web/` for the binary to embed, so that adding one needs no Rust change.
//! `src/server/tests.rs` checks that each of them is served as it is on disk.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

/// An unknown extension stops the build: a browser with `nosniff` needs the right type.
fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("txt") => "text/plain; charset=utf-8",
        _ => panic!(
            "{}: add its extension to content_type in build.rs",
            path.display()
        ),
    }
}

fn collect(dir: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let hidden = path
            .file_name()
            .is_some_and(|n| n.as_encoded_bytes().starts_with(b"."));
        if hidden {
            continue;
        }
        if path.is_dir() {
            collect(&path, found)?;
        } else {
            found.push(path);
        }
    }
    Ok(())
}

fn table(root: &Path, files: &[PathBuf]) -> String {
    let mut code = String::from("pub(super) static ASSETS: &[Asset] = &[\n");
    for file in files {
        let name = file.strip_prefix(root).expect("a file under web/");
        let url = format!("/{}", name.to_str().expect("a UTF-8 file name"));
        let source = file.to_str().expect("a UTF-8 path");
        let kind = content_type(file);
        writeln!(
            code,
            "Asset {{ path: {url:?}, content_type: {kind:?}, body: include_bytes!({source:?}) }},"
        )
        .expect("writing to a string");
    }
    code.push_str("];\n");
    code
}

fn main() -> io::Result<()> {
    println!("cargo::rerun-if-changed=web");
    let manifest = env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo");
    let out = env::var_os("OUT_DIR").expect("set by cargo");
    let root = Path::new(&manifest).join("web");
    let mut files = Vec::new();
    collect(&root, &mut files)?;
    files.sort();
    fs::write(Path::new(&out).join("assets.rs"), table(&root, &files))
}
