//! The files of `web/`, embedded by `build.rs`.

pub(super) struct Asset {
    pub path: &'static str,
    pub content_type: &'static str,
    pub body: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

/// The file served at `path`; `/` is the page.
pub(super) fn find(path: &str) -> Option<&'static Asset> {
    let path = if path == "/" { "/index.html" } else { path };
    ASSETS.iter().find(|asset| asset.path == path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_page_by_exact_name_only() {
        assert_eq!(find("/").unwrap().path, "/index.html");
        assert!(find("/index.html").is_some());
        for path in [
            "",
            "index.html",
            "//index.html",
            "/../Cargo.toml",
            "/INDEX.html",
        ] {
            assert!(find(path).is_none(), "{path:?}");
        }
    }
}
