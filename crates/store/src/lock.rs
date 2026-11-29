//! Which project files an instance of Iskra has open, so that another instance does not open
//! one too: two would each save into it, and the last to save would undo the other's work.
//!
//! An instance holds a lock for each file it has open, on a file of its own in the user's
//! temporary folder, named by the project's path; the project file itself is SQLite's to lock.
//! The system lets a lock go when the process ends, a crash too, so none is ever left behind
//! by an instance that is gone. Within one process a file is held once: the engine keeps the
//! lock of the file it has open and lets it go when it opens another.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};

use crate::{Result, StoreError};

/// The lock of one project file, held while this lives.
#[derive(Debug)]
pub struct ProjectLock {
    path: PathBuf,
    _file: File,
}

impl ProjectLock {
    /// Take the lock of the project file at `path`, which need not exist yet. Fails with
    /// [`StoreError::InUse`] where another instance holds it.
    pub fn take(path: &Path) -> Result<Self> {
        let io = |source| StoreError::Io { path: path.to_path_buf(), source };
        let folder = std::env::temp_dir().join("iskra-open");
        std::fs::create_dir_all(&folder).map_err(io)?;
        let file = File::options().create(true).truncate(false).write(true).open(folder.join(lock_name(path))).map_err(io)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { path: path.to_path_buf(), _file: file }),
            Err(TryLockError::WouldBlock) => Err(StoreError::InUse { path: path.to_path_buf() }),
            Err(TryLockError::Error(source)) => Err(io(source)),
        }
    }

    /// The project file this is the lock of.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether this is the lock of the project file at `path`, however it is written.
    pub fn is_of(&self, path: &Path) -> bool {
        lock_name(&self.path) == lock_name(path)
    }
}

/// The name of the lock of the project at `path`: the same for every way of writing the path
/// to one file, as far as the system can say (the file, or else its folder, made canonical).
fn lock_name(path: &Path) -> String {
    let canonical = path.canonicalize().ok().or_else(|| {
        let folder = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
        Some(folder.canonicalize().ok()?.join(path.file_name()?))
    });
    let written = canonical.unwrap_or_else(|| path.to_path_buf()).to_string_lossy().into_owned();
    // A file system that ignores case, as macOS's and Windows' do by default, has one file for
    // both cases.
    let written = if cfg!(any(target_os = "macos", windows)) { written.to_lowercase() } else { written };
    // FNV-1a, the same in every build: two versions of the app must agree on the name.
    let hash = written.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}.lock")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_held_once_and_let_go_with_its_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Film.iskra");
        let held = ProjectLock::take(&path).unwrap();
        // Another open of the same file, as another instance would make, written another way.
        let again = dir.path().join(".").join("Film.iskra");
        assert!(matches!(ProjectLock::take(&again), Err(StoreError::InUse { .. })));
        assert!(held.is_of(&again) && !held.is_of(&dir.path().join("Other.iskra")));
        assert!(ProjectLock::take(&dir.path().join("Other.iskra")).is_ok(), "another file is free");
        drop(held);
        assert!(ProjectLock::take(&path).is_ok(), "let go, it can be taken");
    }
}
