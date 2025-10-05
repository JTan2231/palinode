use std::path::Path;

use crate::util::result::{PalinodeError, PalinodeResult};

/// Ensures a directory exists, creating it if missing.
pub fn ensure_dir(path: &Path) -> PalinodeResult<()> {
    if path.exists() {
        return Ok(());
    }

    std::fs::create_dir_all(path)?;
    Ok(())
}

/// Performs a shallow delete of a directory if it exists.
pub fn try_remove_dir(path: &Path) -> PalinodeResult<()> {
    if path.exists() {
        std::fs::remove_dir_all(path)?;
    }
    Ok(())
}

/// Placeholder secure wipe that currently performs a best-effort removal.
pub fn wipe_dir(path: &Path) -> PalinodeResult<()> {
    // TODO(S8): replace with secure deletion strategy defined in teardown thread.
    try_remove_dir(path)
}

/// Guarded helper that asserts host paths stay under an expected prefix.
pub fn assert_within(prefix: &Path, candidate: &Path) -> PalinodeResult<()> {
    if !candidate.starts_with(prefix) {
        return Err(PalinodeError::Message(format!(
            "path {candidate:?} escapes sandbox prefix {prefix:?}"
        )));
    }

    Ok(())
}
