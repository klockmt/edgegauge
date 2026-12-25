//! Lists every file of `web/`, but its tests, for the binary to embed, so that adding one needs no Rust change.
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

/// Every file of the page, sorted. `web/tests/` holds the page's tests, not the page.
fn page_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    collect(root, &mut files)?;
    let tests = root.join("tests");
    files.retain(|file| !file.starts_with(&tests));
    files.sort();
    Ok(files)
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
    let files = page_files(&root)?;
    fs::write(Path::new(&out).join("assets.rs"), table(&root, &files))
}

/// Run by `tests/build_script.rs`: cargo does not test a build script by itself.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_the_page_without_its_tests_and_hidden_files() {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("page-files");
        let _ = fs::remove_dir_all(&root);
        let made = [
            "index.html",
            ".hidden",
            "tests/a.test.js",
            "fonts/tests/kept.txt",
        ];
        for name in made {
            let file = root.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "").unwrap();
        }
        let wanted = [root.join("fonts/tests/kept.txt"), root.join("index.html")];
        assert_eq!(page_files(&root).unwrap(), wanted);
    }
}
