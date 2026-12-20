//! A command that someone can watch and stop. It belongs to the thread that runs the command; without
//! one, as on the command line, nothing here does anything.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Result;

use crate::outcome::{Verdict, stop};

#[derive(Clone, Default)]
pub struct Job {
    cancelled: Arc<AtomicBool>,
    stage: Arc<Mutex<String>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Job>> = const { RefCell::new(None) };
}

impl Job {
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
