//! A made-up `/proc` and `/sys` tree for the tests of this module.

use std::path::{Path, PathBuf};

use crate::testing::TempDir;

pub struct Tree(TempDir);

impl Tree {
    pub fn new() -> Tree {
        Tree(TempDir::new("collect"))
    }

    pub fn root(&self) -> &Path {
        self.0.path()
    }

    pub fn file(&self, path: &str, content: impl AsRef<[u8]>) -> &Tree {
        std::fs::write(self.parent_of(path), content).expect("a made-up file");
        self
    }

    pub fn link(&self, path: &str, target: &str) -> &Tree {
        std::os::unix::fs::symlink(target, self.parent_of(path)).expect("a made-up link");
        self
    }

    fn parent_of(&self, path: &str) -> PathBuf {
        let path = self.root().join(path);
        let parent = path.parent().expect("a path below the root");
        std::fs::create_dir_all(parent).expect("the made-up directories");
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_files_and_links_with_their_directories() {
        let tree = Tree::new();
        tree.file("a/b/c", "1").link("a/d", "b");
        let read = std::fs::read_to_string(tree.root().join("a/d/c"));
        assert_eq!(read.expect("the file behind the link"), "1");
    }
}
