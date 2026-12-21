//! A command that someone can watch and stop. It belongs to the thread that runs the command; without
//! one, as on the command line, nothing here does anything.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Result;

use crate::outcome::{Verdict, stop};

#[derive(Clone, Default)]
pub struct Job {
    cancelled: Arc<AtomicBool>,
    stage: Arc<Mutex<String>>,
    /// The folders that it may name files in. `None` is no limit, as on the command line.
    roots: Option<Arc<Vec<PathBuf>>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Job>> = const { RefCell::new(None) };
}

impl Job {
    /// A job that may name files only in `roots`, which are full paths without links.
    pub fn within(roots: Arc<Vec<PathBuf>>) -> Job {
        Job {
            roots: Some(roots),
            ..Job::default()
        }
    }

    /// Runs `work` as this job.
    pub fn run<T>(&self, work: impl FnOnce() -> T) -> T {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                CURRENT.with(|c| c.borrow_mut().take());
            }
        }
        CURRENT.with(|c| *c.borrow_mut() = Some(self.clone()));
        let _reset = Reset;
        work()
    }

    /// Ends the programs that the job runs, and lets it start no more.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// What it is at, in a few words.
    pub fn stage(&self) -> String {
        let stage = self.stage.lock().unwrap_or_else(PoisonError::into_inner);
        stage.clone()
    }
}

pub fn stage(name: &str) {
    CURRENT.with(|c| {
        if let Some(job) = &*c.borrow() {
            let mut stage = job.stage.lock().unwrap_or_else(PoisonError::into_inner);
            *stage = name.to_string();
        }
    });
}

/// Runs `work` outside of this thread's job, so that it is done also after the job was cancelled.
pub fn apart<T>(work: impl FnOnce() -> T) -> T {
    let job = CURRENT.with(|c| c.borrow_mut().take());
    let done = work();
    CURRENT.with(|c| *c.borrow_mut() = job);
    done
}

/// Runs `work` as this thread's job, which may name files in `folder` too: one that a command made itself.
pub fn also_within<T>(folder: &Path, work: impl FnOnce() -> T) -> T {
    let Some(job) = CURRENT.with(|c| c.borrow().clone()) else {
        return work();
    };
    let mut wider = job.clone();
    if let (Some(roots), Ok(folder)) = (&job.roots, folder.canonicalize()) {
        wider.roots = Some(Arc::new([&roots[..], &[folder]].concat()));
    }
    let done = wider.run(work);
    CURRENT.with(|c| *c.borrow_mut() = Some(job));
    done
}

/// An error unless this job may name `path`. Links are followed first, and what does not exist yet is
/// judged by the folder that it would be in.
pub fn allowed(path: &Path) -> Result<()> {
    let Some(roots) = CURRENT.with(|c| c.borrow().as_ref().and_then(|job| job.roots.clone()))
    else {
        return Ok(());
    };
    let refuse = |why: &str| {
        let message = format!(
            "{} {why}; `rattle-anything mcp --root DIR` names a folder that tools may use",
            path.display()
        );
        Err(stop(Verdict::Failed, "outside_roots", message))
    };
    if roots.is_empty() {
        return refuse("cannot be used, since this server was started without a project folder");
    }
    let full = std::path::absolute(path)?;
    let mut there = full.as_path();
    let real = loop {
        match there.canonicalize() {
            Ok(real) => break real,
            // A link that leads nowhere could lead anywhere later.
            Err(_) if there.symlink_metadata().is_ok() => return refuse("cannot be followed"),
            Err(_) => match there.parent() {
                Some(parent) => there = parent,
                None => return refuse("has no folder"),
            },
        }
    };
    let rest = full.strip_prefix(there).unwrap_or(Path::new(""));
    let plain = |c: std::path::Component| matches!(c, std::path::Component::Normal(_));
    if !rest.components().all(plain) || !roots.iter().any(|root| real.starts_with(root)) {
        return refuse("is outside of the folders that this server may use");
    }
    Ok(())
}

/// Whether `name` is one of Bazel's own output links at the root of `unit`.
pub(crate) fn bazel_link_name(unit: &Path, name: &std::ffi::OsStr) -> bool {
    let text = name.to_string_lossy();
    if matches!(text.as_ref(), "bazel-bin" | "bazel-out" | "bazel-testlogs") {
        return true;
    }
    unit.file_name()
        .is_some_and(|dir| text.as_ref() == format!("bazel-{}", dir.to_string_lossy()))
}

/// An error if a link in `unit`, a unit's folder, leads to where this job may name no files: its files are
/// read and written by their names. Bazel's own links at the unit root are left out.
pub fn unlinked(unit: &Path) -> Result<()> {
    if roots().is_none() {
        return Ok(());
    }
    let mut seen = std::collections::HashSet::new();
    let mut folders = vec![unit.to_path_buf()];
    if let Ok(real) = unit.canonicalize() {
        seen.insert(real);
    }
    while let Some(folder) = folders.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            // Whoever wants the unit says that there is none.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                let path = entry.path();
                let real = path.canonicalize().unwrap_or_else(|_| path.clone());
                if seen.insert(real) {
                    folders.push(path);
                }
            } else if kind.is_symlink() {
                if folder == unit && bazel_link_name(unit, &entry.file_name()) {
                    continue;
                }
                let path = entry.path();
                allowed(&path)?;
                if let Ok(target) = path.canonicalize()
                    && target.is_dir()
                    && seen.insert(target.clone())
                {
                    folders.push(target);
                }
            }
        }
    }
    Ok(())
}

/// The folders that this job may name files in, if it has a limit.
pub fn roots() -> Option<Arc<Vec<PathBuf>>> {
    CURRENT.with(|c| c.borrow().as_ref().and_then(|job| job.roots.clone()))
}

/// An error once this thread's job was cancelled.
pub fn check() -> Result<()> {
    let cancelled = CURRENT.with(|c| {
        c.borrow()
            .as_ref()
            .is_some_and(|job| job.cancelled.load(Ordering::SeqCst))
    });
    if cancelled {
        return Err(stop(Verdict::Failed, "cancelled", "cancelled"));
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_job_names_files_only_in_its_roots() {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let base = base.join(format!("rattle-anything-roots-{}", std::process::id()));
        let (root, other) = (base.join("root"), base.join("root-2"));
        std::fs::create_dir_all(root.join("in")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::os::unix::fs::symlink(&other, root.join("out")).unwrap();
        std::os::unix::fs::symlink(base.join("later"), root.join("nowhere")).unwrap();
        let job = Job::within(Arc::new(vec![root.clone()]));
        let allowed = |path: &str| job.run(|| allowed(&root.join(path)).is_ok());
        for path in ["", "in", "in/new/file", "in/../in"] {
            assert!(allowed(path), "{path}");
        }
        for path in [
            "..",
            "../root-2",
            "out",
            "out/new",
            "nowhere",
            "new/../../root-2",
            "/etc",
        ] {
            assert!(!allowed(path), "{path}");
        }
        let none = Job::within(Arc::default());
        assert!(none.run(|| super::allowed(&root)).is_err());
        // Without a job, as on the command line, there is no limit.
        assert!(super::allowed(&other).is_ok());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn what_runs_apart_is_not_cancelled() {
        let job = Job::default();
        job.cancel();
        job.run(|| {
            assert!(check().is_err());
            assert!(apart(check).is_ok());
            assert!(check().is_err());
        });
    }

    #[test]
    fn unlinked_recurses_into_in_root_symlinks_and_tightens_bazel_links() {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let base = base.join(format!("rattle-anything-unlinked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, outside) = (base.join("root"), base.join("outside"));
        let unit = root.join("unit");
        let nested = root.join("shared");
        std::fs::create_dir_all(&unit).unwrap();
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret"), "x").unwrap();

        let job = Job::within(Arc::new(vec![root.clone()]));
        // An in-root symlinked directory containing a cycle is safe and terminates.
        std::os::unix::fs::symlink(&nested, unit.join("linked")).unwrap();
        std::os::unix::fs::symlink(&unit, nested.join("back")).unwrap();
        assert!(job.run(|| unlinked(&unit)).is_ok());

        // Real Bazel output links at unit root remain exempted.
        std::os::unix::fs::symlink(&outside, unit.join("bazel-bin")).unwrap();
        std::os::unix::fs::symlink(&outside, unit.join("bazel-unit")).unwrap();
        assert!(job.run(|| unlinked(&unit)).is_ok());

        // Arbitrary `bazel-*` symlink names are refused.
        std::os::unix::fs::symlink(&outside, unit.join("bazel-evil")).unwrap();
        assert!(job.run(|| unlinked(&unit)).is_err());
        std::fs::remove_file(unit.join("bazel-evil")).unwrap();

        // A symlink to an outside file hidden inside an in-root symlinked directory is refused.
        std::os::unix::fs::symlink(outside.join("secret"), nested.join("escape")).unwrap();
        assert!(job.run(|| unlinked(&unit)).is_err());

        std::fs::remove_dir_all(&base).unwrap();
    }
}
