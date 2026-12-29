//! Room on the disk that a backup goes to.

use std::path::Path;

/// The free bytes at `path`, or at the nearest folder above it that
/// exists: the destination of a first backup is often not there yet.
/// `None` when the system does not say.
pub fn free_space(path: &Path) -> Option<u64> {
    let existing = path.ancestors().find(|folder| folder.exists())?;
    fs4::available_space(existing).ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_does_not_exist_yet_has_the_space_of_its_parent() {
        let there = std::env::temp_dir();
        let missing = there.join("gosh-not-there").join("deeper");
        assert!(free_space(&there).unwrap() > 0);
        assert!(free_space(&missing).unwrap() > 0);
    }

    #[test]
    fn a_path_without_any_existing_folder_is_unknown() {
        assert_eq!(free_space(Path::new("")), None);
    }
}
