//! Where a window under `--hot` has its builds copied to,
//! as Gradle writes each over the last.

use std::{
    fs::{self, File},
    io,
};

use camino::Utf8Path;
use tempfile::TempDir;

use super::gradle::{self, Built};

/// Free once the process that made it is gone, however that ended.
const LOCK: &str = "lock";

/// The copies of one window, deleted with this.
pub(crate) struct Copies {
    dir: TempDir,
    _held: File,
}

impl Copies {
    /// In `dir`, along with those of other windows.
    pub(super) fn within(dir: &Utf8Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        // Until there is a lock in the new one,
        // it looks like one that was left behind.
        let looking = File::create(dir.join(LOCK))?;
        looking.lock()?;
        for entry in dir.read_dir_utf8()? {
            let other = entry?.into_path();
            let held = File::open(other.join(LOCK)).is_ok_and(|lock| lock.try_lock().is_err());
            if other.is_dir() && !held {
                // One that can't be deleted is in nobody's way.
                _ = fs::remove_dir_all(other);
            }
        }
        let dir = TempDir::new_in(dir)?;
        let held = File::create(dir.path().join(LOCK))?;
        held.lock()?;
        Ok(Self { dir, _held: held })
    }

    pub(super) fn path(&self) -> &Utf8Path {
        utf8(&self.dir)
    }
}

/// A copy of a build, deleted with this unless it is to [stay](Self::stay).
pub(super) struct Aside {
    pub(super) built: Built,
    dir: TempDir,
}

impl Aside {
    /// A copy of `built` in `dir`.
    pub(super) fn of(built: &Built, dir: &Utf8Path) -> io::Result<Self> {
        let dir = TempDir::new_in(dir)?;
        Ok(Self {
            built: gradle::copied(built, utf8(&dir))?,
            dir,
        })
    }

    /// Leave it to go with the window's other [`Copies`].
    pub(super) fn stay(self) -> Built {
        _ = self.dir.keep();
        self.built
    }
}

fn utf8(dir: &TempDir) -> &Utf8Path {
    Utf8Path::from_path(dir.path()).expect("random letters in a UTF-8 path")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_window_left_behind_is_deleted_by_the_next() {
        let scratch = tempfile::tempdir().unwrap();
        let dir = Utf8Path::from_path(scratch.path()).unwrap().join("copies");
        let open = Copies::within(&dir).unwrap();
        let crashed = dir.join("crashed");
        fs::create_dir_all(crashed.join("first")).unwrap();
        File::create(crashed.join(LOCK)).unwrap();

        let next = Copies::within(&dir).unwrap();
        assert!(!crashed.exists());
        assert!(open.path().is_dir(), "its window is still there");
        assert_ne!(open.path(), next.path());
        drop((open, next));
        let left: Vec<_> = dir.read_dir_utf8().unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "the lock: {left:?}");
    }
}
