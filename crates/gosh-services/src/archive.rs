//! ZIP archive creation replicating `backup.gd::_archive`:
//! the **whole destination folder** is archived into
//! `<owner>-backup-<date>.zip` inside itself. Symlinks are skipped,
//! entry names matching an exclude pattern (Godot wildcards) are
//! skipped at every level, and the archive is published atomically
//! (temp file + rename) with progress messages identical to the
//! original.

use crate::ServiceResult;
use crate::timeutil::random_hex;
use gosh_core::wildcard::is_excluded;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

pub const ERR_OPEN: &str = "Cannot open ZIP at the destination.";
pub const ERR_WRITE: &str = "Failed to write ZIP.";
pub const ERR_REPLACE: &str = "Cannot replace destination ZIP.";
pub const ERR_CANCELLED: &str = "Archive cancelled.";

fn cancelled(flag: &AtomicBool) -> bool {
    flag.load(Ordering::Relaxed)
}

/// Write failure naming the entry that failed, so users can find
/// the offending file instead of a bare "Failed to write ZIP.".
fn write_error(rel: &Path) -> String {
    format!("{ERR_WRITE} ({})", zip_name(rel))
}

fn file_permissions(path: &Path) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(metadata) = fs::metadata(path)
            && metadata.mode() & 0o111 != 0
        {
            return 0o755;
        }
    }
    let _ = path;
    0o644
}

/// Joins path components with `/` for use as a ZIP entry name.
fn zip_name(rel: &Path) -> String {
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Creates `root/<filename>` as described above. `report` receives
/// the progress message lines ("Creating ZIP", "Preparing ZIP · N
/// files", "Archiving i / n · path").
pub fn create_archive(
    root: &Path,
    filename: &str,
    compression: u8,
    exclude_patterns: &[String],
    cancel: &AtomicBool,
    report: &mut dyn FnMut(String),
) -> ServiceResult<()> {
    // Defence in depth: the archive name must be one plain file
    // name inside `root`, whatever the caller composed.
    if filename.is_empty() || filename.contains(['/', '\\']) || filename == ".." || filename == "."
    {
        return Err(ERR_OPEN.to_string());
    }
    let temp = root.join(format!("{filename}.partial-{}", random_hex(8)));
    let result = create_inner(
        root,
        filename,
        &temp,
        compression,
        exclude_patterns,
        cancel,
        report,
    );
    match result {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error)
        }
    }
}

fn create_inner(
    root: &Path,
    filename: &str,
    temp: &Path,
    compression: u8,
    exclude_patterns: &[String],
    cancel: &AtomicBool,
    report: &mut dyn FnMut(String),
) -> ServiceResult<()> {
    // create_new: never follow a pre-planted symlink or file at the
    // (random) temp path.
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temp)
        .map_err(|_| ERR_OPEN.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let method = if compression == 0 {
        CompressionMethod::Stored
    } else {
        CompressionMethod::Deflated
    };
    let level = i64::from(compression.min(9));
    let file_options = SimpleFileOptions::default()
        .compression_method(method)
        .compression_level(Some(level))
        .unix_permissions(0o644);
    let dir_options = SimpleFileOptions::default()
        .compression_method(method)
        .compression_level(Some(level))
        .unix_permissions(0o755);

    report("Creating ZIP".to_string());

    // Discovery phase: walk like the original (stack of directories),
    // recording explicit directory entries and the file list.
    let mut dirs: Vec<PathBuf> = vec![PathBuf::new()];
    let mut entries: Vec<PathBuf> = Vec::new(); // directories to add explicitly
    let mut files: Vec<PathBuf> = Vec::new();
    let mut last_progress = Instant::now();
    while let Some(rel) = dirs.pop() {
        if cancelled(cancel) {
            return Err(ERR_CANCELLED.to_string());
        }
        let read_dir = fs::read_dir(root.join(&rel)).map_err(|_| ERR_WRITE.to_string())?;
        for entry in read_dir {
            if cancelled(cancel) {
                return Err(ERR_CANCELLED.to_string());
            }
            let entry = entry.map_err(|_| ERR_WRITE.to_string())?;
            // Keep the OS filename for filesystem access: rebuilding
            // the path from a lossy string would name a file that
            // does not exist for non-UTF-8 names and abort the ZIP.
            // The lossy form is only for exclude matching/labels.
            let name_os = entry.file_name();
            let name = name_os.to_string_lossy().into_owned();
            let child_rel = rel.join(&name_os);
            let child_path = root.join(&child_rel);
            let file_type = entry.file_type().map_err(|_| ERR_WRITE.to_string())?;
            // Skip prior backup archives at the destination root
            // (where this app writes them): yesterday's
            // `<owner>-backup-<date>.zip` must not nest inside
            // today's. Deeper files are repository content and are
            // archived even if their name contains "-backup-".
            let is_prior_zip =
                rel.as_os_str().is_empty() && name.ends_with(".zip") && name.contains("-backup-");
            // Never archive another run's in-progress staging file
            // (it would be copied while still growing).
            let is_staging = rel.as_os_str().is_empty() && name.contains(".partial-");
            let skip = file_type.is_symlink()
                || child_path == *temp
                || zip_name(&child_rel) == filename
                || is_prior_zip
                || is_staging
                || is_excluded(&name, exclude_patterns);
            if !skip {
                if file_type.is_dir() {
                    entries.push(child_rel.clone());
                    dirs.push(child_rel);
                } else if file_type.is_file() {
                    files.push(child_rel);
                }
            }
            if last_progress.elapsed().as_millis() > 40 {
                report(format!("Preparing ZIP · {} files", files.len()));
                last_progress = Instant::now();
            }
        }
    }

    for dir in &entries {
        zip.add_directory(format!("{}/", zip_name(dir)), dir_options)
            .map_err(|_| ERR_WRITE.to_string())?;
    }

    let total = files.len();
    let mut buffer = vec![0u8; 1024 * 1024];
    for (i, rel) in files.iter().enumerate() {
        if cancelled(cancel) {
            return Err(ERR_CANCELLED.to_string());
        }
        report(format!(
            "Archiving {} / {} · {}",
            i + 1,
            total,
            zip_name(rel)
        ));
        // Preserve the owner-executable bit so restored scripts
        // and hooks stay runnable; other modes keep the defaults.
        let options = file_options.unix_permissions(file_permissions(&root.join(rel)));
        zip.start_file(zip_name(rel), options)
            .map_err(|_| write_error(rel))?;
        let mut source = fs::File::open(root.join(rel)).map_err(|_| write_error(rel))?;
        // Copy at most the length seen at open time, so a file
        // being appended to concurrently cannot grow the archive
        // entry without bound.
        let mut remaining = source.metadata().map(|m| m.len()).unwrap_or(u64::MAX);
        loop {
            if cancelled(cancel) {
                return Err(ERR_CANCELLED.to_string());
            }
            if remaining == 0 {
                break;
            }
            let want = usize::try_from(remaining.min(buffer.len() as u64)).unwrap_or(buffer.len());
            let read = source
                .read(&mut buffer[..want])
                .map_err(|_| write_error(rel))?;
            if read == 0 {
                break;
            }
            remaining -= read as u64;
            zip.write_all(&buffer[..read])
                .map_err(|_| write_error(rel))?;
        }
    }

    let file = zip.finish().map_err(|_| ERR_WRITE.to_string())?;
    // Flush the archive to disk before the rename publishes it over
    // any previous ZIP, then flush the directory so the rename
    // itself survives a crash (best-effort on platforms where a
    // directory cannot be opened/synced this way).
    file.sync_all().map_err(|_| ERR_WRITE.to_string())?;
    drop(file);
    fs::rename(temp, root.join(filename)).map_err(|_| ERR_REPLACE.to_string())?;
    if let Ok(dir) = fs::File::open(root) {
        let _ = dir.sync_all();
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn test_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gosh-archive-test-{name}-{}-{}",
            std::process::id(),
            random_hex(4)
        ));
        fs::create_dir_all(dir.join("fixture/example/.git")).unwrap();
        fs::write(dir.join("fixture/example/example.txt"), "original\n").unwrap();
        fs::write(dir.join("fixture/example/skip.tmp"), "").unwrap();
        fs::write(dir.join("fixture/example/.git/config"), "x").unwrap();
        dir
    }

    fn zip_names(path: &Path) -> Vec<String> {
        let file = fs::File::open(path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut names: Vec<String> = (0..archive.len())
            .map(|i| {
                archive
                    .by_index(i)
                    .unwrap()
                    .name()
                    .map(|n| n.into_owned())
                    .unwrap_or_default()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn archives_whole_tree_with_excludes() {
        let root = test_root("basic");
        let cancel = AtomicBool::new(false);
        let mut messages = Vec::new();
        create_archive(
            &root,
            "fixture-backup-2026-01-01.zip",
            6,
            &[".git".to_string(), "*.tmp".to_string()],
            &cancel,
            &mut |m| messages.push(m),
        )
        .unwrap();
        let zip_path = root.join("fixture-backup-2026-01-01.zip");
        let names = zip_names(&zip_path);
        assert!(
            names.contains(&"fixture/example/example.txt".to_string()),
            "{names:?}"
        );
        assert!(
            !names.iter().any(|n| n.ends_with(".tmp")),
            "excluded: {names:?}"
        );
        assert!(
            !names.iter().any(|n| n.contains(".git")),
            "excluded: {names:?}"
        );
        // No leftover temp file, no self-inclusion on a second run.
        assert_eq!(
            fs::read_dir(&root).unwrap().count(),
            2,
            "only fixture/ and the zip"
        );
        let mut sink = |_| {};
        create_archive(
            &root,
            "fixture-backup-2026-01-01.zip",
            6,
            &[],
            &cancel,
            &mut sink,
        )
        .unwrap();
        let names = zip_names(&zip_path);
        assert!(
            !names.iter().any(|n| n.ends_with(".zip")),
            "never archives itself"
        );

        // Content survives the round trip.
        let file = fs::File::open(&zip_path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut entry = archive.by_name("fixture/example/example.txt").unwrap();
        let mut text = String::new();
        entry.read_to_string(&mut text).unwrap();
        assert_eq!(text, "original\n");
        assert!(messages.iter().any(|m| m.starts_with("Archiving 1 / ")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn nested_backup_named_zip_is_archived() {
        let root = test_root("nested-zip");
        // Repository content whose name happens to contain
        // "-backup-" must be archived; only root-level archives
        // written by this app are skipped.
        fs::write(
            root.join("fixture/example/inner-backup-2020-01-01.zip"),
            "content",
        )
        .unwrap();
        let cancel = AtomicBool::new(false);
        let mut sink = |_| {};
        create_archive(
            &root,
            "fixture-backup-2026-01-01.zip",
            6,
            &[],
            &cancel,
            &mut sink,
        )
        .unwrap();
        let names = zip_names(&root.join("fixture-backup-2026-01-01.zip"));
        assert!(
            names.contains(&"fixture/example/inner-backup-2020-01-01.zip".to_string()),
            "{names:?}"
        );
        let _ = fs::remove_dir_all(&root);
    }

    // Linux allows arbitrary byte filenames; APFS requires valid
    // UTF-8, so the fixture cannot be created on macOS.
    #[cfg(target_os = "linux")]
    #[test]
    fn non_utf8_filenames_are_archived_not_fatal() {
        use std::os::unix::ffi::OsStringExt;
        let root = test_root("nonutf8");
        let odd = std::ffi::OsString::from_vec(vec![0x66, 0x80, 0x2e, 0x74, 0x78, 0x74]);
        fs::write(root.join("fixture/example").join(&odd), "odd\n").unwrap();
        let cancel = AtomicBool::new(false);
        let mut sink = |_| {};
        create_archive(
            &root,
            "fixture-backup-2026-01-01.zip",
            6,
            &[".git".to_string()],
            &cancel,
            &mut sink,
        )
        .unwrap();
        let names = zip_names(&root.join("fixture-backup-2026-01-01.zip"));
        assert!(
            names
                .iter()
                .any(|n| n.starts_with("fixture/example/f") && n.ends_with(".txt")),
            "{names:?}"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cancelled_archive_leaves_nothing() {
        let root = test_root("cancel");
        let cancel = AtomicBool::new(true);
        let mut sink = |_| {};
        let err = create_archive(&root, "out.zip", 6, &[], &cancel, &mut sink).unwrap_err();
        assert_eq!(err, ERR_CANCELLED);
        assert!(!root.join("out.zip").exists());
        let leftovers: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("partial"))
            .collect();
        assert!(leftovers.is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
