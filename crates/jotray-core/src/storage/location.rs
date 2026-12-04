//! Default data-directory resolution and one-time legacy migration.

use crate::error::{Error, Result};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Component, Path, PathBuf};
use tempfile::{Builder, TempDir};

const LEGACY_HOME_DIRECTORY_NAME: &str = ".fleek";
const STAGING_PREFIX: &str = ".wisp-migration-";

#[cfg(target_os = "linux")]
const DATA_DIRECTORY_NAME: &str = "wisp";
#[cfg(not(target_os = "linux"))]
const DATA_DIRECTORY_NAME: &str = "Wisp";

#[cfg(target_os = "linux")]
const LEGACY_JOTRAY_DIRECTORY_NAME: &str = "jotray";
#[cfg(not(target_os = "linux"))]
const LEGACY_JOTRAY_DIRECTORY_NAME: &str = "Jotray";

#[cfg(target_os = "linux")]
const LEGACY_SYSTEM_DIRECTORY_NAME: &str = "fleek";
#[cfg(not(target_os = "linux"))]
const LEGACY_SYSTEM_DIRECTORY_NAME: &str = "Fleek";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TargetState {
    Missing,
    Empty,
    Populated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LegacyState {
    Missing,
    Empty,
    Populated,
}

pub(super) fn default_path() -> Result<PathBuf> {
    default_path_from(dirs::data_local_dir())
}

fn default_path_from(data_local_dir: Option<PathBuf>) -> Result<PathBuf> {
    data_local_dir
        .map(|directory| directory.join(DATA_DIRECTORY_NAME))
        .ok_or_else(|| {
            Error::Other("cannot determine the platform-local data directory for Wisp".to_string())
        })
}

pub(super) fn legacy_paths() -> Result<[PathBuf; 3]> {
    legacy_paths_from(dirs::data_local_dir(), dirs::home_dir())
}

fn legacy_paths_from(
    data_local_dir: Option<PathBuf>,
    home_dir: Option<PathBuf>,
) -> Result<[PathBuf; 3]> {
    let data_local_dir = data_local_dir.ok_or_else(|| {
        Error::Other("cannot determine the platform-local directory for legacy data".to_string())
    })?;
    let home_dir = home_dir.ok_or_else(|| {
        Error::Other("cannot determine the home directory for legacy data".to_string())
    })?;
    Ok([
        data_local_dir.join(LEGACY_JOTRAY_DIRECTORY_NAME),
        data_local_dir.join(LEGACY_SYSTEM_DIRECTORY_NAME),
        home_dir.join(LEGACY_HOME_DIRECTORY_NAME),
    ])
}

/// Run default-directory selection, optional migration, and initialization while
/// holding one OS file lock. The lock coordinates new Wisp versions only; it is
/// not a transaction lock for normal workspace writes or an older running Fleek.
pub(super) fn initialize_default<T, F>(
    target: &Path,
    legacy_candidates: &[&Path],
    initialize: F,
) -> Result<T>
where
    F: FnOnce() -> Result<T>,
{
    initialize_default_candidates_with(target, legacy_candidates, initialize, || Ok(()), || Ok(()))
}

#[cfg(test)]
fn initialize_default_with<T, F, B>(
    target: &Path,
    legacy: &Path,
    initialize: F,
    before_install: B,
) -> Result<T>
where
    F: FnOnce() -> Result<T>,
    B: FnOnce() -> Result<()>,
{
    initialize_default_candidates_with(target, &[legacy], initialize, || Ok(()), before_install)
}

fn initialize_default_candidates_with<T, F, A, B>(
    target: &Path,
    legacy_candidates: &[&Path],
    initialize: F,
    after_lock: A,
    before_install: B,
) -> Result<T>
where
    F: FnOnce() -> Result<T>,
    A: FnOnce() -> Result<()>,
    B: FnOnce() -> Result<()>,
{
    let initial_state = target_state(target)?;
    if initial_state != TargetState::Populated {
        select_legacy_source(target, legacy_candidates)?;
    }

    let parent = storage_parent(target)?;
    fs::create_dir_all(parent).map_err(|error| {
        contextual_io(
            "create the parent of Wisp's default data directory",
            parent,
            error,
        )
    })?;

    let lock_path = lock_path(target)?;
    let lock = open_lock(&lock_path)?;
    acquire_lock(&lock, &lock_path)?;

    let current_state = target_state(target)?;
    if current_state == TargetState::Populated {
        return initialize();
    }
    after_lock()?;

    match select_legacy_source(target, legacy_candidates)? {
        None => initialize(),
        Some(legacy) => {
            let staging = Builder::new()
                .prefix(STAGING_PREFIX)
                .tempdir_in(parent)
                .map_err(|error| {
                    contextual_io("create a legacy migration staging directory", parent, error)
                })?;
            copy_directory_contents(legacy, staging.path())?;
            before_install()?;
            install_staging(staging, target)?;
            initialize()
        }
    }
}

fn storage_parent(target: &Path) -> Result<&Path> {
    target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| {
            Error::Other(format!(
                "Wisp's default data directory has no usable parent: {}",
                target.display()
            ))
        })
}

fn lock_path(target: &Path) -> Result<PathBuf> {
    let parent = storage_parent(target)?;
    let name = target.file_name().ok_or_else(|| {
        Error::Other(format!(
            "Wisp's default data directory has no final component: {}",
            target.display()
        ))
    })?;
    let mut lock_name = OsString::from(".");
    lock_name.push(name);
    lock_name.push(".migration.lock");
    Ok(parent.join(lock_name))
}

fn open_lock(path: &Path) -> Result<File> {
    OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(path)
        .map_err(|error| contextual_io("open the default data migration lock", path, error))
}

fn acquire_lock(lock: &File, path: &Path) -> Result<()> {
    match lock.try_lock() {
        Ok(()) => Ok(()),
        Err(TryLockError::WouldBlock) => Err(Error::Other(format!(
            "Wisp's default data directory is being initialized by another process; retry after the lock is released: {}",
            path.display()
        ))),
        Err(TryLockError::Error(error)) => Err(contextual_io(
            "acquire the default data migration lock",
            path,
            error,
        )),
    }
}

fn target_state(path: &Path) -> Result<TargetState> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(TargetState::Missing),
        Err(error) => {
            return Err(contextual_io(
                "inspect Wisp's default data directory",
                path,
                error,
            ));
        }
    };

    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        return Err(Error::Other(format!(
            "Wisp's default data directory must not be a symbolic link: {}",
            path.display()
        )));
    }
    if !file_type.is_dir() {
        return Err(Error::Other(format!(
            "Wisp's default data directory is not a directory: {}",
            path.display()
        )));
    }

    let mut entries = fs::read_dir(path)
        .map_err(|error| contextual_io("read Wisp's default data directory", path, error))?;
    match entries.next() {
        None => Ok(TargetState::Empty),
        Some(Ok(_)) => Ok(TargetState::Populated),
        Some(Err(error)) => Err(contextual_io(
            "read an entry in Wisp's default data directory",
            path,
            error,
        )),
    }
}

fn legacy_directory_state(path: &Path) -> Result<LegacyState> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(LegacyState::Missing);
        }
        Err(error) => {
            return Err(contextual_io(
                "inspect the legacy Fleek data directory",
                path,
                error,
            ));
        }
    };

    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        return Err(Error::Other(format!(
            "the legacy Fleek data directory must not be a symbolic link: {}",
            path.display()
        )));
    }
    if !file_type.is_dir() {
        return Err(Error::Other(format!(
            "the legacy Fleek data path is not a directory: {}",
            path.display()
        )));
    }
    let mut entries = fs::read_dir(path)
        .map_err(|error| contextual_io("read a legacy Fleek data directory", path, error))?;
    match entries.next() {
        None => Ok(LegacyState::Empty),
        Some(Ok(_)) => Ok(LegacyState::Populated),
        Some(Err(error)) => Err(contextual_io(
            "read an entry in a legacy Fleek data directory",
            path,
            error,
        )),
    }
}

fn select_legacy_source<'a>(
    target: &Path,
    legacy_candidates: &'a [&'a Path],
) -> Result<Option<&'a Path>> {
    for &candidate in legacy_candidates {
        let state = legacy_directory_state(candidate)?;
        // Missing and empty candidates can become populated before the lock is
        // acquired, so reject overlaps before creating the target parent or lock.
        reject_overlapping_paths(candidate, target)?;
        if state == LegacyState::Populated {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

fn copy_directory_contents(source: &Path, destination: &Path) -> Result<()> {
    let entries = fs::read_dir(source)
        .map_err(|error| contextual_io("read a legacy Fleek directory", source, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            contextual_io("read an entry in a legacy Fleek directory", source, error)
        })?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        copy_entry(&source_path, &destination_path)?;
    }
    Ok(())
}

fn copy_entry(source: &Path, destination: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(source)
        .map_err(|error| contextual_io("inspect a legacy Fleek entry", source, error))?;
    let file_type = metadata.file_type();

    if file_type.is_symlink() {
        return Err(Error::Other(format!(
            "legacy Fleek data contains a symbolic link, which cannot be migrated safely: {}",
            source.display()
        )));
    }
    if file_type.is_dir() {
        fs::create_dir(destination).map_err(|error| {
            contextual_io(
                "create a directory in the migration staging area",
                destination,
                error,
            )
        })?;
        return copy_directory_contents(source, destination);
    }
    if file_type.is_file() {
        fs::copy(source, destination).map_err(|error| {
            Error::Other(format!(
                "failed to copy legacy Fleek file {} to {}: {error}",
                source.display(),
                destination.display()
            ))
        })?;
        return Ok(());
    }

    Err(Error::Other(format!(
        "legacy Fleek data contains an unsupported special file: {}",
        source.display()
    )))
}

fn install_staging(staging: TempDir, target: &Path) -> Result<()> {
    match target_state(target)? {
        TargetState::Populated => return Ok(()),
        TargetState::Missing => {}
        TargetState::Empty => {
            fs::remove_dir(target).map_err(|error| {
                contextual_io(
                    "remove the confirmed-empty default data directory before migration",
                    target,
                    error,
                )
            })?;
        }
    }

    fs::rename(staging.path(), target).map_err(|error| {
        Error::Other(format!(
            "failed to install migrated Fleek data from {} to {}: {error}",
            staging.path().display(),
            target.display()
        ))
    })?;
    // The directory now lives at `target`; disarm TempDir's cleanup of its old name.
    let _installed_path = staging.keep();
    Ok(())
}

fn reject_overlapping_paths(legacy: &Path, target: &Path) -> Result<()> {
    let resolved_legacy = resolve_existing_prefix(legacy)?;
    let resolved_target = resolve_existing_prefix(target)?;
    if resolved_legacy.starts_with(&resolved_target)
        || resolved_target.starts_with(&resolved_legacy)
    {
        return Err(Error::Other(format!(
            "legacy Fleek and default Wisp data directories overlap and cannot be migrated safely: {} and {}",
            legacy.display(),
            target.display()
        )));
    }
    Ok(())
}

/// Resolve symlinks in the deepest existing prefix while retaining missing
/// trailing components. This detects aliases even when the final target does not exist.
fn resolve_existing_prefix(path: &Path) -> Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| contextual_io("resolve the current directory", Path::new("."), error))?
            .join(path)
    };
    let mut cursor = absolute.as_path();
    let mut missing = Vec::new();

    loop {
        match fs::symlink_metadata(cursor) {
            Ok(_) => {
                let mut resolved = fs::canonicalize(cursor).map_err(|error| {
                    contextual_io("resolve a data-directory path", cursor, error)
                })?;
                for component in missing.iter().rev() {
                    resolved.push(component);
                }
                return Ok(resolved);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let component = match cursor.components().next_back() {
                    Some(Component::Normal(component)) => component,
                    Some(Component::CurDir | Component::ParentDir) | None => {
                        return Err(Error::Other(format!(
                            "cannot safely resolve an uncreated data-directory path containing '.' or '..': {}",
                            path.display()
                        )));
                    }
                    Some(Component::Prefix(_) | Component::RootDir) => {
                        return Err(Error::Other(format!(
                            "cannot resolve data-directory path: {}",
                            path.display()
                        )));
                    }
                };
                missing.push(component.to_os_string());
                cursor = cursor.parent().ok_or_else(|| {
                    Error::Other(format!(
                        "cannot resolve data-directory path: {}",
                        path.display()
                    ))
                })?;
            }
            Err(error) => {
                return Err(contextual_io(
                    "inspect a data-directory path while checking for overlap",
                    cursor,
                    error,
                ));
            }
        }
    }
}

fn contextual_io(action: &str, path: &Path, error: io::Error) -> Error {
    Error::Other(format!("failed to {action} at {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, Config, Document, Storage, Workspace};
    use std::collections::BTreeMap;
    use std::io::Write;

    #[derive(Debug, PartialEq, Eq)]
    enum SnapshotEntry {
        Directory,
        File(Vec<u8>),
    }

    fn snapshot_tree(root: &Path) -> Result<BTreeMap<PathBuf, SnapshotEntry>> {
        fn visit(
            root: &Path,
            directory: &Path,
            snapshot: &mut BTreeMap<PathBuf, SnapshotEntry>,
        ) -> Result<()> {
            for entry in fs::read_dir(directory)
                .map_err(|error| contextual_io("read a test fixture directory", directory, error))?
            {
                let entry = entry.map_err(|error| {
                    contextual_io("read a test fixture entry", directory, error)
                })?;
                let path = entry.path();
                let relative = path.strip_prefix(root).map_err(|error| {
                    Error::Other(format!(
                        "failed to make {} relative to {}: {error}",
                        path.display(),
                        root.display()
                    ))
                })?;
                let metadata = fs::symlink_metadata(&path)
                    .map_err(|error| contextual_io("inspect a test fixture entry", &path, error))?;
                if metadata.file_type().is_dir() {
                    snapshot.insert(relative.to_path_buf(), SnapshotEntry::Directory);
                    visit(root, &path, snapshot)?;
                } else if metadata.file_type().is_file() {
                    snapshot.insert(
                        relative.to_path_buf(),
                        SnapshotEntry::File(fs::read(&path)?),
                    );
                } else {
                    return Err(Error::Other(format!(
                        "test snapshot contains an unsupported entry: {}",
                        path.display()
                    )));
                }
            }
            Ok(())
        }

        let mut snapshot = BTreeMap::new();
        visit(root, root, &mut snapshot)?;
        Ok(snapshot)
    }

    fn write_rich_legacy(path: &Path) -> Result<Workspace> {
        let storage = Storage::new(path)?;
        let mut workspace = Workspace::new("迁移工作区 🚀");

        let mut notes = Document::new("中文笔记");
        let mut note = Block::new("text");
        note.set_content("你好，Fleek\n组合字符: e\u{301}\nemoji: 🦀");
        notes.add_block(note);

        let mut code = Document::new("Código");
        let mut rust = Block::new("rust");
        rust.set_content("fn main() { println!(\"こんにちは\"); }\n");
        code.add_block(rust);
        let mut binary_text = Block::new("text");
        binary_text.set_content("line one\r\nline two\r\n");
        code.add_block(binary_text);

        workspace.add_document(notes);
        workspace.add_document(code);
        workspace.set_current_document(1)?;
        storage.save_workspace(&workspace)?;

        let config = Config {
            last_workspace_id: Some(workspace.id.clone()),
            ..Config::default()
        };
        config.save_to_file(path.join("config.toml"))?;
        fs::create_dir(path.join("unknown"))?;
        fs::write(
            path.join("unknown").join("opaque.bin"),
            [0, 255, 1, 128, 42],
        )?;
        fs::create_dir(path.join("empty-directory"))?;
        Ok(workspace)
    }

    fn require_error<T>(result: Result<T>) -> Result<String> {
        match result {
            Ok(_) => Err(Error::Other("expected the operation to fail".to_string())),
            Err(error) => Ok(error.to_string()),
        }
    }

    fn staging_entries(parent: &Path) -> Result<Vec<PathBuf>> {
        let mut paths = Vec::new();
        for entry in fs::read_dir(parent)? {
            let entry = entry?;
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with(STAGING_PREFIX)
            {
                paths.push(entry.path());
            }
        }
        Ok(paths)
    }

    fn storage_with_legacy_candidates(
        target: &Path,
        system_legacy: &Path,
        home_legacy: &Path,
    ) -> Result<Storage> {
        Storage::default_from_candidates(target, &[system_legacy, home_legacy])
    }

    #[test]
    fn path_helpers_are_platform_correct_and_side_effect_free() -> Result<()> {
        let directory = TempDir::new()?;
        let missing_data_root = directory.path().join("not-created");
        let resolved = default_path_from(Some(missing_data_root.clone()))?;
        assert_eq!(resolved, missing_data_root.join(DATA_DIRECTORY_NAME));
        assert!(!missing_data_root.exists());

        let local = directory.path().join("local");
        let home = directory.path().join("home");
        let legacy = legacy_paths_from(Some(local.clone()), Some(home.clone()))?;
        assert_eq!(legacy[0], local.join(LEGACY_JOTRAY_DIRECTORY_NAME));
        assert_eq!(legacy[1], local.join(LEGACY_SYSTEM_DIRECTORY_NAME));
        assert_eq!(legacy[2], home.join(LEGACY_HOME_DIRECTORY_NAME));
        assert!(default_path_from(None).is_err());
        assert!(legacy_paths_from(None, Some(home.clone())).is_err());
        assert!(legacy_paths_from(Some(local), None).is_err());

        // The real resolvers are pure: reading their returned paths must not be
        // necessary to verify the platform-specific final components.
        assert_eq!(
            default_path()?.file_name(),
            Some(DATA_DIRECTORY_NAME.as_ref())
        );
        let resolved_legacy = legacy_paths()?;
        assert_eq!(
            resolved_legacy[0].file_name(),
            Some(LEGACY_JOTRAY_DIRECTORY_NAME.as_ref())
        );
        assert_eq!(
            resolved_legacy[1].file_name(),
            Some(LEGACY_SYSTEM_DIRECTORY_NAME.as_ref())
        );
        assert_eq!(
            resolved_legacy[2].file_name(),
            Some(LEGACY_HOME_DIRECTORY_NAME.as_ref())
        );
        Ok(())
    }

    #[test]
    fn invalid_relative_default_path_is_rejected_before_any_directory_is_created() -> Result<()> {
        let directory = TempDir::new()?;
        let target = PathBuf::from(format!(
            "jotray-invalid-relative-target-{}",
            std::process::id()
        ));
        let legacy = directory.path().join("absent-old");
        assert!(!target.exists());

        let message = require_error(Storage::default_at(&target, &legacy))?;

        assert!(message.contains("no usable parent"));
        assert!(!target.exists());
        Ok(())
    }

    #[test]
    fn first_run_initializes_target_and_reuses_fixed_lock() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join(DATA_DIRECTORY_NAME);
        let legacy = directory.path().join(LEGACY_HOME_DIRECTORY_NAME);
        let lock_path = lock_path(&target)?;

        let storage = Storage::default_at(&target, &legacy)?;
        assert_eq!(storage.base_path(), target);
        assert!(target.join("workspaces").is_dir());
        assert!(lock_path.is_file());

        fs::write(&lock_path, b"lock contents survive")?;
        let second = Storage::default_at(&target, &legacy)?;
        assert_eq!(second.base_path(), target);
        assert_eq!(fs::read(&lock_path)?, b"lock contents survive");
        Ok(())
    }

    #[test]
    fn system_legacy_candidate_has_priority_over_home_legacy() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("Wisp");
        let system_legacy = directory.path().join("Fleek");
        let home_legacy = directory.path().join("home-fleek");
        fs::create_dir(&system_legacy)?;
        fs::write(system_legacy.join("origin"), b"system Fleek")?;
        fs::create_dir(&home_legacy)?;
        fs::write(home_legacy.join("origin"), b"home .fleek")?;
        fs::write(home_legacy.join("home-only"), b"must not merge")?;

        storage_with_legacy_candidates(&target, &system_legacy, &home_legacy)?;

        assert_eq!(fs::read(target.join("origin"))?, b"system Fleek");
        assert!(!target.join("home-only").exists());
        assert_eq!(fs::read(system_legacy.join("origin"))?, b"system Fleek");
        assert_eq!(fs::read(home_legacy.join("origin"))?, b"home .fleek");
        Ok(())
    }

    #[test]
    fn missing_system_candidate_falls_back_to_home_legacy() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("Wisp");
        let system_legacy = directory.path().join("missing-Fleek");
        let home_legacy = directory.path().join("home-fleek");
        fs::create_dir(&home_legacy)?;
        fs::write(home_legacy.join("origin"), b"home .fleek")?;

        storage_with_legacy_candidates(&target, &system_legacy, &home_legacy)?;

        assert_eq!(fs::read(target.join("origin"))?, b"home .fleek");
        assert!(!system_legacy.exists());
        assert_eq!(fs::read(home_legacy.join("origin"))?, b"home .fleek");
        Ok(())
    }

    #[test]
    fn completely_empty_system_candidate_falls_back_to_home_legacy() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("Wisp");
        let system_legacy = directory.path().join("Fleek");
        let home_legacy = directory.path().join("home-fleek");
        fs::create_dir(&system_legacy)?;
        fs::create_dir(&home_legacy)?;
        fs::write(home_legacy.join("origin"), b"home .fleek")?;

        storage_with_legacy_candidates(&target, &system_legacy, &home_legacy)?;

        assert_eq!(fs::read(target.join("origin"))?, b"home .fleek");
        assert!(fs::read_dir(&system_legacy)?.next().is_none());
        Ok(())
    }

    #[test]
    fn empty_workspaces_in_system_candidate_still_blocks_home_fallback() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("Wisp");
        let system_legacy = directory.path().join("Fleek");
        let home_legacy = directory.path().join("home-fleek");
        fs::create_dir_all(system_legacy.join("workspaces"))?;
        fs::create_dir(&home_legacy)?;
        fs::write(home_legacy.join("home-only"), b"must not migrate")?;

        storage_with_legacy_candidates(&target, &system_legacy, &home_legacy)?;

        assert!(target.join("workspaces").is_dir());
        assert!(!target.join("home-only").exists());
        assert_eq!(
            fs::read(home_legacy.join("home-only"))?,
            b"must not migrate"
        );
        Ok(())
    }

    #[test]
    fn invalid_system_candidate_does_not_fall_back_to_home_legacy() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("Wisp");
        let system_legacy = directory.path().join("Fleek-file");
        let home_legacy = directory.path().join("home-fleek");
        fs::write(&system_legacy, b"invalid legacy root")?;
        fs::create_dir(&home_legacy)?;
        fs::write(home_legacy.join("home-only"), b"preserved")?;

        let message = require_error(storage_with_legacy_candidates(
            &target,
            &system_legacy,
            &home_legacy,
        ))?;

        assert!(message.contains("legacy Fleek data path is not a directory"));
        assert!(!target.exists());
        assert_eq!(fs::read(&system_legacy)?, b"invalid legacy root");
        assert_eq!(fs::read(home_legacy.join("home-only"))?, b"preserved");
        Ok(())
    }

    #[test]
    fn populated_system_candidate_does_not_inspect_invalid_home_candidate() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("Wisp");
        let system_legacy = directory.path().join("Fleek");
        let home_legacy = directory.path().join("home-fleek-file");
        fs::create_dir(&system_legacy)?;
        fs::write(system_legacy.join("origin"), b"system Fleek")?;
        fs::write(&home_legacy, b"invalid lower-priority root")?;

        storage_with_legacy_candidates(&target, &system_legacy, &home_legacy)?;

        assert_eq!(fs::read(target.join("origin"))?, b"system Fleek");
        assert_eq!(fs::read(&home_legacy)?, b"invalid lower-priority root");
        Ok(())
    }

    #[test]
    fn lock_protected_rescan_can_promote_newly_populated_system_candidate() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("Wisp");
        let system_legacy = directory.path().join("Fleek");
        let home_legacy = directory.path().join("home-fleek");
        fs::create_dir(&system_legacy)?;
        fs::create_dir(&home_legacy)?;
        fs::write(home_legacy.join("origin"), b"home .fleek")?;

        initialize_default_candidates_with(
            &target,
            &[system_legacy.as_path(), home_legacy.as_path()],
            || Storage::new(&target),
            || {
                fs::write(system_legacy.join("origin"), b"late system Fleek")?;
                Ok(())
            },
            || Ok(()),
        )?;

        assert_eq!(fs::read(target.join("origin"))?, b"late system Fleek");
        assert_eq!(
            fs::read(system_legacy.join("origin"))?,
            b"late system Fleek"
        );
        assert_eq!(fs::read(home_legacy.join("origin"))?, b"home .fleek");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn unsafe_system_candidate_entry_does_not_fall_back_to_home_legacy() -> Result<()> {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new()?;
        let target = directory.path().join("Wisp");
        let system_legacy = directory.path().join("Fleek");
        let home_legacy = directory.path().join("home-fleek");
        fs::create_dir(&system_legacy)?;
        symlink(
            directory.path().join("missing"),
            system_legacy.join("dangling"),
        )?;
        fs::create_dir(&home_legacy)?;
        fs::write(home_legacy.join("home-only"), b"preserved")?;

        let message = require_error(storage_with_legacy_candidates(
            &target,
            &system_legacy,
            &home_legacy,
        ))?;

        assert!(message.contains("contains a symbolic link"));
        assert!(!target.exists());
        assert_eq!(fs::read(home_legacy.join("home-only"))?, b"preserved");
        assert!(staging_entries(directory.path())?.is_empty());
        Ok(())
    }

    #[test]
    fn lock_path_obstruction_preserves_legacy_and_retry_succeeds() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let legacy = directory.path().join("old");
        fs::create_dir(&legacy)?;
        fs::write(legacy.join("marker"), b"legacy")?;
        let lock_path = lock_path(&target)?;
        fs::create_dir(&lock_path)?;

        let message = require_error(Storage::default_at(&target, &legacy))?;

        assert!(message.contains("open the default data migration lock"));
        assert_eq!(fs::read(legacy.join("marker"))?, b"legacy");
        assert!(!target.exists());

        fs::remove_dir(&lock_path)?;
        Storage::default_at(&target, &legacy)?;
        assert_eq!(fs::read(target.join("marker"))?, b"legacy");
        assert_eq!(fs::read(legacy.join("marker"))?, b"legacy");
        Ok(())
    }

    #[test]
    fn migration_preserves_complete_tree_bytes_and_source() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new").join(DATA_DIRECTORY_NAME);
        let legacy = directory.path().join(LEGACY_HOME_DIRECTORY_NAME);
        let workspace = write_rich_legacy(&legacy)?;
        let before = snapshot_tree(&legacy)?;

        let storage = Storage::default_at(&target, &legacy)?;

        assert_eq!(snapshot_tree(&target)?, before);
        assert_eq!(snapshot_tree(&legacy)?, before);
        let migrated_config = Config::load_from_file(target.join("config.toml"))?;
        assert_eq!(
            migrated_config.last_workspace_id.as_deref(),
            Some(workspace.id.as_str())
        );
        let loaded = storage.load_workspace(&workspace.id)?;
        assert_eq!(loaded.documents.len(), 2);
        assert_eq!(
            loaded.documents[0].blocks[0].content,
            "你好，Fleek\n组合字符: e\u{301}\nemoji: 🦀"
        );
        assert_eq!(
            loaded.documents[1].blocks[0].content,
            "fn main() { println!(\"こんにちは\"); }\n"
        );
        assert_eq!(
            fs::read(target.join("unknown").join("opaque.bin"))?,
            [0, 255, 1, 128, 42]
        );
        Ok(())
    }

    #[test]
    fn completely_empty_target_is_replaced_by_migration() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let legacy = directory.path().join("old");
        fs::create_dir(&target)?;
        fs::create_dir(&legacy)?;
        fs::write(legacy.join("marker"), b"legacy")?;

        Storage::default_at(&target, &legacy)?;

        assert_eq!(fs::read(target.join("marker"))?, b"legacy");
        assert_eq!(fs::read(legacy.join("marker"))?, b"legacy");
        assert!(target.join("workspaces").is_dir());
        Ok(())
    }

    #[test]
    fn even_empty_workspaces_makes_target_authoritative() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let legacy = directory.path().join("old");
        fs::create_dir_all(target.join("workspaces"))?;
        fs::create_dir(&legacy)?;
        fs::write(legacy.join("config.toml"), b"legacy")?;

        Storage::default_at(&target, &legacy)?;

        assert!(!target.join("config.toml").exists());
        assert_eq!(fs::read(legacy.join("config.toml"))?, b"legacy");
        Ok(())
    }

    #[test]
    fn populated_target_wins_and_repeat_start_does_not_merge() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let legacy = directory.path().join("old");
        fs::create_dir_all(target.join("workspaces"))?;
        fs::write(target.join("config.toml"), b"target-v1")?;
        fs::create_dir(&legacy)?;
        fs::write(legacy.join("config.toml"), b"legacy")?;

        Storage::default_at(&target, &legacy)?;
        fs::write(target.join("config.toml"), b"target-v2")?;
        Storage::default_at(&target, &legacy)?;

        assert_eq!(fs::read(target.join("config.toml"))?, b"target-v2");
        assert_eq!(fs::read(legacy.join("config.toml"))?, b"legacy");
        Ok(())
    }

    #[test]
    fn populated_target_does_not_inspect_invalid_legacy_root() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let legacy = directory.path().join("old-file");
        fs::create_dir_all(target.join("workspaces"))?;
        fs::write(target.join("marker"), b"target")?;
        fs::write(&legacy, b"not a legacy directory")?;

        Storage::default_at(&target, &legacy)?;

        assert_eq!(fs::read(target.join("marker"))?, b"target");
        assert_eq!(fs::read(&legacy)?, b"not a legacy directory");
        Ok(())
    }

    #[test]
    fn explicit_storage_is_isolated_from_default_migration() -> Result<()> {
        let directory = TempDir::new()?;
        let explicit = directory.path().join("explicit");
        let target = directory.path().join("new-default");
        let legacy = directory.path().join("old-default");
        fs::create_dir(&legacy)?;
        fs::write(legacy.join("marker"), b"legacy")?;

        let storage = Storage::new(&explicit)?;

        assert_eq!(storage.base_path(), explicit);
        assert!(explicit.join("workspaces").is_dir());
        assert!(!target.exists());
        assert_eq!(fs::read(legacy.join("marker"))?, b"legacy");
        Ok(())
    }

    #[test]
    fn target_file_and_bad_parent_are_rejected_without_touching_source() -> Result<()> {
        let directory = TempDir::new()?;
        let legacy = directory.path().join("old");
        fs::create_dir(&legacy)?;
        fs::write(legacy.join("marker"), b"legacy")?;

        let target_file = directory.path().join("target-file");
        fs::write(&target_file, b"not a directory")?;
        let file_error = require_error(Storage::default_at(&target_file, &legacy))?;
        assert!(file_error.contains("not a directory"));

        let bad_parent = directory.path().join("bad-parent");
        fs::write(&bad_parent, b"file")?;
        let bad_target = bad_parent.join("target");
        let parent_error = require_error(Storage::default_at(&bad_target, &legacy))?;
        assert!(parent_error.contains("inspect"));
        assert_eq!(fs::read(legacy.join("marker"))?, b"legacy");
        Ok(())
    }

    #[test]
    fn legacy_root_file_is_rejected_without_publishing_target() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let legacy = directory.path().join("old");
        fs::write(&legacy, b"not a directory")?;

        let message = require_error(Storage::default_at(&target, &legacy))?;

        assert!(message.contains("legacy Fleek data path is not a directory"));
        assert!(!target.exists());
        Ok(())
    }

    #[test]
    fn inaccessible_legacy_path_component_is_reported_without_publishing_target() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let legacy_parent = directory.path().join("legacy-parent-file");
        fs::write(&legacy_parent, b"ordinary file")?;
        let legacy = legacy_parent.join("old");

        let message = require_error(Storage::default_at(&target, &legacy))?;

        assert!(message.contains("inspect the legacy Fleek data directory"));
        assert!(!target.exists());
        assert_eq!(fs::read(&legacy_parent)?, b"ordinary file");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn root_and_recursive_symlinks_are_rejected_including_dangling_links() -> Result<()> {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new()?;
        let missing = directory.path().join("missing");

        let target_link = directory.path().join("target-link");
        symlink(&missing, &target_link)?;
        let target_error = require_error(Storage::default_at(
            &target_link,
            &directory.path().join("absent-old"),
        ))?;
        assert!(target_error.contains("must not be a symbolic link"));

        let legacy_link = directory.path().join("legacy-link");
        symlink(&missing, &legacy_link)?;
        let root_error = require_error(Storage::default_at(
            &directory.path().join("new-root"),
            &legacy_link,
        ))?;
        assert!(root_error.contains("legacy Fleek data directory must not be a symbolic link"));

        let legacy = directory.path().join("legacy-tree");
        fs::create_dir(&legacy)?;
        symlink(&missing, legacy.join("dangling"))?;
        let recursive_error = require_error(Storage::default_at(
            &directory.path().join("new-tree"),
            &legacy,
        ))?;
        assert!(recursive_error.contains("contains a symbolic link"));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn copy_failure_is_not_published_and_can_be_retried() -> Result<()> {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let legacy = directory.path().join("old");
        fs::create_dir(&legacy)?;
        let failing_entry = legacy.join("entry");
        symlink(directory.path().join("missing"), &failing_entry)?;

        let first_error = require_error(Storage::default_at(&target, &legacy))?;
        assert!(first_error.contains("symbolic link"));
        assert!(!target.exists());
        assert!(staging_entries(directory.path())?.is_empty());

        fs::remove_file(&failing_entry)?;
        fs::write(&failing_entry, b"retry succeeds")?;
        Storage::default_at(&target, &legacy)?;
        assert_eq!(fs::read(target.join("entry"))?, b"retry succeeds");
        assert!(staging_entries(directory.path())?.is_empty());
        Ok(())
    }

    #[test]
    fn ordinary_file_copy_failure_preserves_source_and_can_retry() -> Result<()> {
        let directory = TempDir::new()?;
        let source = directory.path().join("source.txt");
        let missing_parent = directory.path().join("missing-parent");
        let destination = missing_parent.join("destination.txt");
        fs::write(&source, b"source bytes")?;

        let message = require_error(copy_entry(&source, &destination))?;

        assert!(message.contains("failed to copy legacy Fleek file"));
        assert_eq!(fs::read(&source)?, b"source bytes");
        assert!(!destination.exists());

        fs::create_dir(&missing_parent)?;
        copy_entry(&source, &destination)?;
        assert_eq!(fs::read(&destination)?, b"source bytes");
        assert_eq!(fs::read(&source)?, b"source bytes");
        Ok(())
    }

    #[test]
    fn directory_copy_obstruction_preserves_source_and_can_retry() -> Result<()> {
        let directory = TempDir::new()?;
        let source = directory.path().join("source-directory");
        let destination = directory.path().join("destination");
        fs::create_dir(&source)?;
        fs::write(source.join("marker"), b"source")?;
        fs::write(&destination, b"obstruction")?;

        let message = require_error(copy_entry(&source, &destination))?;

        assert!(message.contains("create a directory in the migration staging area"));
        assert_eq!(fs::read(source.join("marker"))?, b"source");
        assert_eq!(fs::read(&destination)?, b"obstruction");

        fs::remove_file(&destination)?;
        copy_entry(&source, &destination)?;
        assert_eq!(fs::read(destination.join("marker"))?, b"source");
        assert_eq!(fs::read(source.join("marker"))?, b"source");
        Ok(())
    }

    #[test]
    fn unreadable_copy_root_reports_context_without_modifying_it() -> Result<()> {
        let directory = TempDir::new()?;
        let source_file = directory.path().join("not-a-directory");
        let destination = directory.path().join("destination");
        fs::write(&source_file, b"source")?;
        fs::create_dir(&destination)?;

        let message = require_error(copy_directory_contents(&source_file, &destination))?;

        assert!(message.contains("read a legacy Fleek directory"));
        assert_eq!(fs::read(&source_file)?, b"source");
        assert!(fs::read_dir(&destination)?.next().is_none());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn special_file_in_legacy_tree_is_rejected() -> Result<()> {
        use std::os::unix::net::UnixListener;

        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let legacy = directory.path().join("old");
        fs::create_dir(&legacy)?;
        let socket_path = legacy.join("socket");
        let _listener = UnixListener::bind(&socket_path)?;

        let message = require_error(Storage::default_at(&target, &legacy))?;

        assert!(message.contains("unsupported special file"));
        assert!(!target.exists());
        Ok(())
    }

    #[test]
    fn damaged_first_candidate_is_copied_for_parser_without_falling_back() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let system_legacy = directory.path().join("Fleek");
        let home_legacy = directory.path().join("home-fleek");
        let damaged = b"theme = [ definitely not TOML \xff\x00";
        fs::create_dir_all(system_legacy.join("workspaces"))?;
        fs::write(system_legacy.join("config.toml"), damaged)?;
        fs::create_dir(&home_legacy)?;
        fs::write(home_legacy.join("home-only"), b"must not migrate")?;

        storage_with_legacy_candidates(&target, &system_legacy, &home_legacy)?;

        assert_eq!(fs::read(target.join("config.toml"))?, damaged);
        assert!(!target.join("home-only").exists());
        assert_eq!(
            fs::read(home_legacy.join("home-only"))?,
            b"must not migrate"
        );
        assert!(matches!(
            Config::load_from_file(target.join("config.toml")),
            Err(Error::Io(_)) | Err(Error::Toml(_))
        ));
        Ok(())
    }

    #[test]
    fn competing_lock_is_reported_and_drop_releases_it() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let legacy = directory.path().join("old");
        let lock_path = lock_path(&target)?;
        fs::create_dir_all(storage_parent(&target)?)?;
        let held_lock = open_lock(&lock_path)?;
        acquire_lock(&held_lock, &lock_path)?;

        let message = require_error(Storage::default_at(&target, &legacy))?;
        assert!(message.contains("another process"));
        assert!(!target.exists());

        drop(held_lock);
        Storage::default_at(&target, &legacy)?;
        let released_lock = open_lock(&lock_path)?;
        acquire_lock(&released_lock, &lock_path)?;
        Ok(())
    }

    #[test]
    fn nonempty_competing_target_wins_at_install_recheck() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let legacy = directory.path().join("old");
        fs::create_dir(&legacy)?;
        fs::write(legacy.join("legacy-marker"), b"legacy")?;

        initialize_default_with(
            &target,
            &legacy,
            || Storage::new(&target),
            || {
                fs::create_dir(&target)?;
                fs::write(target.join("competitor-marker"), b"competitor")?;
                Ok(())
            },
        )?;

        assert_eq!(fs::read(target.join("competitor-marker"))?, b"competitor");
        assert!(!target.join("legacy-marker").exists());
        assert_eq!(fs::read(legacy.join("legacy-marker"))?, b"legacy");
        assert!(staging_entries(directory.path())?.is_empty());
        Ok(())
    }

    #[test]
    fn empty_competing_target_can_be_replaced_at_install_recheck() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let legacy = directory.path().join("old");
        fs::create_dir(&legacy)?;
        fs::write(legacy.join("legacy-marker"), b"legacy")?;

        initialize_default_with(
            &target,
            &legacy,
            || Storage::new(&target),
            || {
                fs::create_dir(&target)?;
                Ok(())
            },
        )?;

        assert_eq!(fs::read(target.join("legacy-marker"))?, b"legacy");
        assert!(target.join("workspaces").is_dir());
        Ok(())
    }

    #[test]
    fn rename_install_failure_cleans_staging_and_can_retry() -> Result<()> {
        let directory = TempDir::new()?;
        let missing_parent = directory.path().join("missing-parent");
        let target = missing_parent.join("new");
        let first_staging = Builder::new()
            .prefix(STAGING_PREFIX)
            .tempdir_in(directory.path())?;
        let first_staging_path = first_staging.path().to_path_buf();
        fs::write(first_staging.path().join("marker"), b"first")?;

        let message = require_error(install_staging(first_staging, &target))?;

        assert!(message.contains("failed to install migrated Fleek data"));
        assert!(!target.exists());
        assert!(!first_staging_path.exists());

        fs::create_dir(&missing_parent)?;
        let second_staging = Builder::new()
            .prefix(STAGING_PREFIX)
            .tempdir_in(directory.path())?;
        fs::write(second_staging.path().join("marker"), b"retry")?;
        install_staging(second_staging, &target)?;
        assert_eq!(fs::read(target.join("marker"))?, b"retry");
        Ok(())
    }

    #[test]
    fn nested_missing_target_is_rejected_before_source_is_modified() -> Result<()> {
        let directory = TempDir::new()?;
        let legacy = directory.path().join("old");
        let target = legacy.join("missing-parent").join("new");
        fs::create_dir(&legacy)?;
        fs::write(legacy.join("marker"), b"legacy")?;
        let before = snapshot_tree(&legacy)?;

        let message = require_error(Storage::default_at(&target, &legacy))?;

        assert!(message.contains("overlap"));
        assert_eq!(snapshot_tree(&legacy)?, before);
        assert!(!target.exists());
        assert!(staging_entries(&legacy)?.is_empty());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_target_parent_aliasing_legacy_is_rejected_before_writes() -> Result<()> {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new()?;
        let legacy = directory.path().join("old");
        fs::create_dir(&legacy)?;
        fs::write(legacy.join("marker"), b"legacy")?;
        let alias = directory.path().join("alias");
        symlink(&legacy, &alias)?;
        let target = alias.join("missing-parent").join("new");
        let before = snapshot_tree(&legacy)?;

        let message = require_error(Storage::default_at(&target, &legacy))?;

        assert!(message.contains("overlap"));
        assert_eq!(snapshot_tree(&legacy)?, before);
        assert!(!legacy.join("missing-parent").exists());
        assert!(staging_entries(&legacy)?.is_empty());
        Ok(())
    }

    #[test]
    fn unresolved_parent_component_is_rejected_conservatively() -> Result<()> {
        let directory = TempDir::new()?;
        let legacy = directory.path().join("old");
        fs::create_dir(&legacy)?;
        let target = directory.path().join("missing").join("..").join("new");

        let message = require_error(Storage::default_at(&target, &legacy))?;

        assert!(message.contains("cannot safely resolve"));
        assert!(!directory.path().join("missing").exists());
        Ok(())
    }

    #[test]
    fn path_identity_reports_dangling_aliases_and_invalid_components() -> Result<()> {
        let directory = TempDir::new()?;
        let bad_parent = directory.path().join("ordinary-file");
        fs::write(&bad_parent, b"file")?;
        let invalid_child = bad_parent.join("child");

        let invalid_message = require_error(resolve_existing_prefix(&invalid_child))?;
        assert!(invalid_message.contains("checking for overlap"));

        let relative = Path::new("jotray-nonexistent-relative-path-for-identity-test");
        let resolved_relative = resolve_existing_prefix(relative)?;
        assert!(resolved_relative.is_absolute());
        assert!(resolved_relative.ends_with(relative));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn path_identity_reports_dangling_symlink_without_following_it() -> Result<()> {
        use std::os::unix::fs::symlink;

        let directory = TempDir::new()?;
        let dangling = directory.path().join("dangling");
        symlink(directory.path().join("missing"), &dangling)?;

        let message = require_error(resolve_existing_prefix(&dangling))?;

        assert!(message.contains("resolve a data-directory path"));
        Ok(())
    }

    #[test]
    fn open_lock_does_not_truncate_existing_contents() -> Result<()> {
        let directory = TempDir::new()?;
        let target = directory.path().join("new");
        let path = lock_path(&target)?;
        let mut file = File::create(&path)?;
        file.write_all(b"persistent lock metadata")?;
        drop(file);

        let lock = open_lock(&path)?;
        acquire_lock(&lock, &path)?;

        assert_eq!(fs::read(path)?, b"persistent lock metadata");
        Ok(())
    }
}
