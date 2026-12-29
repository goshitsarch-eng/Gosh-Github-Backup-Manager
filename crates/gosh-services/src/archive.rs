//! The ZIP after a backup: `<owner>-backup-<date>.zip` in the folder of
//! the backup, with the repositories of that backup.
//!
//! Nothing else goes in. People choose folders such as their documents,
//! and what is there beside the repositories is not part of a backup.
//!
//! Symlinks are skipped, and so is every name that matches an exclude
//! pattern (Godot wildcards), at every level. The file gets its name when
//! it is complete (temp file + rename).

use crate::ServiceResult;
use crate::backup::BackupControl;
use crate::timeutil::random_hex;
use gosh_core::wildcard::is_excluded;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

pub const ERR_OPEN: &str = "Cannot open ZIP at the destination.";
pub const ERR_WRITE: &str = "Failed to write ZIP.";
pub const ERR_REPLACE: &str = "Cannot replace destination ZIP.";
pub const ERR_CANCELLED: &str = "The ZIP was cancelled.";

/// Files from this size on need the larger fields of ZIP64, or the ZIP
/// fails at 4 GiB. A little below, because a file that does not get
/// smaller gets a little larger.
const LARGE: u64 = 0xF000_0000;

/// What happens with the ZIP right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZipStep {
    /// Looks for the files, and has found this many.
    Counting { files: usize },
    /// Bytes of the files, before they get smaller. When all of them are
    /// in, the file still has to reach the disk.
    Packing { done: u64, all: u64 },
}

/// Waits while people pause the backup. An error when they stop it.
fn go_on(control: &BackupControl) -> ServiceResult<()> {
    while !control.cancel.load(Ordering::Relaxed) {
        if !control.paused.load(Ordering::Relaxed) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(ERR_CANCELLED.to_string())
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

/// Packs `folders`, which are relative to `root`, into `root/<filename>`.
pub fn create_archive(
    root: &Path,
    filename: &str,
    folders: &[PathBuf],
    compression: u8,
    exclude_patterns: &[String],
    control: &BackupControl,
    report: &mut dyn FnMut(ZipStep),
) -> ServiceResult<()> {
    // Defence in depth: the archive name must be one plain file
    // name inside `root`, whatever the caller composed.
    if filename.is_empty() || filename.contains(['/', '\\']) || filename == ".." || filename == "."
    {
        return Err(ERR_OPEN.to_string());
    }
    let temp = root.join(format!("{filename}.partial-{}", random_hex(8)));
    // create_new: never follow a pre-planted symlink or file at the
    // (random) temp path.
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|_| ERR_OPEN.to_string())?;
    let result = find(root, folders, exclude_patterns, control, report)
        .and_then(|found| pack(file, root, &found, compression, control, report))
        .and_then(|()| fs::rename(&temp, root.join(filename)).map_err(|_| ERR_REPLACE.to_string()));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    } else if let Ok(dir) = fs::File::open(root) {
        // So that the rename itself survives a crash; best-effort on
        // platforms where a directory cannot be opened/synced this way.
        let _ = dir.sync_all();
    }
    result
}

/// What goes into the ZIP, relative to its root.
#[derive(Default)]
struct Found {
    folders: Vec<PathBuf>,
    files: Vec<(PathBuf, u64)>,
}

impl Found {
    /// Adds a folder of the backup and the ones above it, unless one of
    /// them is excluded, missing, or a link to somewhere else.
    fn add_backup(&mut self, root: &Path, folder: &Path, exclude_patterns: &[String]) -> bool {
        let mut above: Vec<&Path> = folder.ancestors().collect();
        above.retain(|path| !path.as_os_str().is_empty());
        above.reverse();
        let fits = above.iter().all(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            !is_excluded(&name, exclude_patterns)
                && fs::symlink_metadata(root.join(path)).is_ok_and(|data| data.is_dir())
        });
        if fits {
            for path in above {
                // The one above belongs to several repositories of an owner.
                if !self.folders.iter().any(|known| known == path) {
                    self.folders.push(path.to_path_buf());
                }
            }
        }
        fits
    }
}

fn find(
    root: &Path,
    folders: &[PathBuf],
    exclude_patterns: &[String],
    control: &BackupControl,
    report: &mut dyn FnMut(ZipStep),
) -> ServiceResult<Found> {
    let mut found = Found::default();
    let mut open: Vec<PathBuf> = Vec::new();
    for folder in folders {
        if found.add_backup(root, folder, exclude_patterns) {
            open.push(folder.clone());
        }
    }
    while let Some(rel) = open.pop() {
        let read_dir = fs::read_dir(root.join(&rel)).map_err(|_| write_error(&rel))?;
        for entry in read_dir {
            go_on(control)?;
            let entry = entry.map_err(|_| write_error(&rel))?;
            // Keep the OS filename for filesystem access: rebuilding
            // the path from a lossy string would name a file that
            // does not exist for non-UTF-8 names and abort the ZIP.
            // The lossy form is only for exclude matching/labels.
            let name = entry.file_name();
            let child = rel.join(&name);
            let file_type = entry.file_type().map_err(|_| write_error(&child))?;
            if file_type.is_symlink() || is_excluded(&name.to_string_lossy(), exclude_patterns) {
                continue;
            }
            if file_type.is_dir() {
                found.folders.push(child.clone());
                open.push(child);
            } else if file_type.is_file() {
                let size = entry.metadata().map_or(0, |data| data.len());
                found.files.push((child, size));
            }
        }
        report(ZipStep::Counting {
            files: found.files.len(),
        });
    }
    Ok(found)
}

fn pack(
    file: fs::File,
    root: &Path,
    found: &Found,
    compression: u8,
    control: &BackupControl,
    report: &mut dyn FnMut(ZipStep),
) -> ServiceResult<()> {
    let mut zip = zip::ZipWriter::new(file);
    let method = if compression == 0 {
        CompressionMethod::Stored
    } else {
        CompressionMethod::Deflated
    };
    let options = SimpleFileOptions::default()
        .compression_method(method)
        .compression_level(Some(i64::from(compression.min(9))));
    for folder in &found.folders {
        zip.add_directory(
            format!("{}/", zip_name(folder)),
            options.unix_permissions(0o755),
        )
        .map_err(|_| write_error(folder))?;
    }

    let all = found.files.iter().map(|(_, size)| size).sum();
    let mut before = 0;
    report(ZipStep::Packing { done: 0, all });
    let mut buffer = vec![0u8; 1024 * 1024];
    for (rel, size) in &found.files {
        go_on(control)?;
        // Preserve the owner-executable bit so restored scripts
        // and hooks stay runnable; other modes keep the defaults.
        let options = options.unix_permissions(file_permissions(&root.join(rel)));
        let mut source = fs::File::open(root.join(rel)).map_err(|_| write_error(rel))?;
        // Copy at most the length seen at open time, so a file
        // being appended to concurrently cannot grow the archive
        // entry without bound.
        let mut remaining = source.metadata().map(|m| m.len()).unwrap_or(u64::MAX);
        zip.start_file(zip_name(rel), options.large_file(remaining >= LARGE))
            .map_err(|_| write_error(rel))?;
        let mut copied = 0;
        while remaining > 0 {
            go_on(control)?;
            let want = usize::try_from(remaining.min(buffer.len() as u64)).unwrap_or(buffer.len());
            let read = source
                .read(&mut buffer[..want])
                .map_err(|_| write_error(rel))?;
            if read == 0 {
                break;
            }
            remaining -= read as u64;
            copied += read as u64;
            zip.write_all(&buffer[..read])
                .map_err(|_| write_error(rel))?;
            // Inside of a file as well: one alone can have gigabytes.
            report(ZipStep::Packing {
                done: before + copied.min(*size),
                all,
            });
        }
        before += size;
    }
    report(ZipStep::Packing { done: all, all });

    // On the disk before the rename puts it over an earlier ZIP.
    let file = zip.finish().map_err(|_| ERR_WRITE.to_string())?;
    file.sync_all().map_err(|_| ERR_WRITE.to_string())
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

    fn backup() -> Vec<PathBuf> {
        vec![PathBuf::from("fixture/example")]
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
    fn archives_the_backup_with_excludes() {
        let root = test_root("basic");
        let control = BackupControl::default();
        let mut steps = Vec::new();
        create_archive(
            &root,
            "fixture-backup-2026-01-01.zip",
            &backup(),
            6,
            &[".git".to_string(), "*.tmp".to_string()],
            &control,
            &mut |step| steps.push(step),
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
            &backup(),
            6,
            &[],
            &control,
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
        let all = "original\n".len() as u64;
        assert_eq!(steps[0], ZipStep::Counting { files: 1 });
        assert!(steps.contains(&ZipStep::Packing { done: 0, all }));
        assert_eq!(steps.last(), Some(&ZipStep::Packing { done: all, all }));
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
        let control = BackupControl::default();
        let mut sink = |_| {};
        create_archive(
            &root,
            "fixture-backup-2026-01-01.zip",
            &backup(),
            6,
            &[],
            &control,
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
        let control = BackupControl::default();
        let mut sink = |_| {};
        create_archive(
            &root,
            "fixture-backup-2026-01-01.zip",
            &backup(),
            6,
            &[".git".to_string()],
            &control,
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

    /// Somebody had their documents as the folder of the backup, and the ZIP
    /// took all of them.
    #[test]
    fn what_is_beside_the_backup_stays_out() {
        let root = test_root("beside");
        fs::create_dir_all(root.join("private")).unwrap();
        fs::write(root.join("private/diary.txt"), "mine").unwrap();
        fs::write(root.join("letter.txt"), "mine").unwrap();
        fs::create_dir_all(root.join("fixture/other")).unwrap();
        fs::write(root.join("fixture/other/notes.txt"), "mine").unwrap();
        let folders = [backup(), vec![PathBuf::from("fixture/missing")]].concat();
        create_archive(
            &root,
            "out.zip",
            &folders,
            6,
            &[],
            &BackupControl::default(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(
            zip_names(&root.join("out.zip")),
            [
                "fixture/",
                "fixture/example/",
                "fixture/example/.git/",
                "fixture/example/.git/config",
                "fixture/example/example.txt",
                "fixture/example/skip.tmp",
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// One large file looked as if nothing happened any more.
    #[test]
    fn a_large_file_reports_on_its_way() {
        let root = test_root("large");
        let all = 3 * 1024 * 1024 + 11;
        fs::write(root.join("fixture/example/large.bin"), vec![7u8; all - 10]).unwrap();
        let mut seen = Vec::new();
        create_archive(
            &root,
            "out.zip",
            &backup(),
            1,
            &[".git".to_string()],
            &BackupControl::default(),
            &mut |step| {
                if let ZipStep::Packing { done, all } = step {
                    seen.push((done, all));
                }
            },
        )
        .unwrap();
        assert!(seen.is_sorted(), "{seen:?}");
        assert!(seen.len() >= 5, "{seen:?}");
        // The nine bytes of the text belong to it.
        let all = all as u64 - 1;
        assert_eq!(seen.last(), Some(&(all, all)));
        let _ = fs::remove_dir_all(&root);
    }

    /// A repository with a pack of more than 4 GiB lost the whole ZIP. The
    /// zeros take no time to write, and next to no space in the ZIP.
    #[test]
    fn a_file_over_four_gigabytes_fits() {
        let root = test_root("huge");
        let size = 4 * 1024 * 1024 * 1024 + 123;
        let huge = fs::File::create(root.join("fixture/example/huge.pack")).unwrap();
        huge.set_len(size).unwrap();
        drop(huge);
        create_archive(
            &root,
            "out.zip",
            &backup(),
            1,
            &[],
            &BackupControl::default(),
            &mut |_| {},
        )
        .unwrap();
        let file = fs::File::open(root.join("out.zip")).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let entry = archive.by_name("fixture/example/huge.pack").unwrap();
        assert_eq!(entry.size(), size);
        let _ = fs::remove_dir_all(&root);
    }

    /// The button said "Paused", and the ZIP went on.
    #[test]
    fn a_paused_archive_waits() {
        let root = test_root("pause");
        let control = BackupControl::default();
        control.paused.store(true, Ordering::Relaxed);
        let (worker, folder) = (control.clone(), root.clone());
        let work = std::thread::spawn(move || {
            create_archive(&folder, "out.zip", &backup(), 6, &[], &worker, &mut |_| {})
        });
        std::thread::sleep(Duration::from_millis(400));
        assert!(!work.is_finished());
        assert!(!root.join("out.zip").exists());
        control.paused.store(false, Ordering::Relaxed);
        work.join().unwrap().unwrap();
        assert!(root.join("out.zip").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cancelled_archive_leaves_nothing() {
        let root = test_root("cancel");
        let control = BackupControl::default();
        control.cancel.store(true, Ordering::Relaxed);
        let mut sink = |_| {};
        let err =
            create_archive(&root, "out.zip", &backup(), 6, &[], &control, &mut sink).unwrap_err();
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
