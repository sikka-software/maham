//! Test-only helpers.
//!
//! Some sandboxed environments deny access to the OS temp directory, so tests
//! create scratch directories under the workspace's ignored `target/` folder.

use std::path::Path;

pub fn tempdir() -> tempfile::TempDir {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/maham-test-tmp");
    std::fs::create_dir_all(&base).expect("create test temp directory");
    tempfile::Builder::new()
        .prefix("maham-")
        .tempdir_in(&base)
        .expect("create test tempdir")
}
