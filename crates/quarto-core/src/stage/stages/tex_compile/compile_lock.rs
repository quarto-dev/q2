/*
 * stage/stages/tex_compile/compile_lock.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.7 of the TeX output epic (D52).
 */

//! The compile lock: one TeX build at a time in a process.
//!
//! Pass 2 of a project render runs documents on a rayon pool, and preview can render several
//! paths at once. Concurrent builds in one directory share files (`missfont.log`,
//! `texput.log`, `\openout` files), and concurrent first runs race on LuaLaTeX's font
//! database. Taking this lock once per compile, at the stage level, removes both races. The
//! `tinytex` crate keeps its own distribution-wide lock for `tlmgr` mutations; that lock
//! serializes installs only, never a compile (D26).
//!
//! The lock is not re-entrant (`std`'s `Mutex` is not), so a compile must take it exactly
//! once. The wait polls `try_lock` so a cancelled render stops waiting, and a poisoned lock
//! (a panic inside an earlier compile) is recovered: the lock guards no data.

use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::Duration;

use crate::stage::Cancellation;

/// How often a waiting compile re-checks the lock and its cancellation token.
const POLL: Duration = Duration::from_millis(10);

/// A lock that admits one compile at a time.
pub struct CompileLock {
    inner: Mutex<()>,
}

/// Proof that the holder is the one compile running. Dropping it admits the next compile.
#[must_use = "dropping the guard releases the compile lock"]
pub struct CompileGuard<'a> {
    _guard: MutexGuard<'a, ()>,
}

/// The render was cancelled while it waited for the compile lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CancelledWhileWaiting;

impl CompileLock {
    pub const fn new() -> Self {
        Self {
            inner: Mutex::new(()),
        }
    }

    /// The lock every compile in the process shares.
    pub fn global() -> &'static CompileLock {
        static GLOBAL: CompileLock = CompileLock::new();
        &GLOBAL
    }

    /// Wait for the lock. `on_wait` runs once, the first time another compile holds it.
    ///
    /// Returns [`CancelledWhileWaiting`] when `cancellation` fires before the lock is free.
    pub fn acquire(
        &self,
        cancellation: &Cancellation,
        on_wait: impl FnOnce(),
    ) -> Result<CompileGuard<'_>, CancelledWhileWaiting> {
        let mut on_wait = Some(on_wait);
        loop {
            match self.inner.try_lock() {
                Ok(guard) => return Ok(CompileGuard { _guard: guard }),
                Err(TryLockError::Poisoned(poisoned)) => {
                    return Ok(CompileGuard {
                        _guard: poisoned.into_inner(),
                    });
                }
                Err(TryLockError::WouldBlock) => {}
            }
            if cancellation.is_cancelled() {
                return Err(CancelledWhileWaiting);
            }
            if let Some(f) = on_wait.take() {
                f();
            }
            std::thread::sleep(POLL);
        }
    }
}

impl Default for CompileLock {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    #[test]
    fn concurrent_compiles_run_one_at_a_time() {
        use rayon::prelude::*;
        let lock = CompileLock::new();
        let inside = AtomicUsize::new(0);
        let max_inside = AtomicUsize::new(0);
        let cancel = Cancellation::new();
        (0..8).into_par_iter().for_each(|_| {
            let guard = lock.acquire(&cancel, || {}).unwrap();
            let now = inside.fetch_add(1, Ordering::SeqCst) + 1;
            max_inside.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(20));
            inside.fetch_sub(1, Ordering::SeqCst);
            drop(guard);
        });
        assert_eq!(max_inside.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_compile_cancelled_while_waiting_stops_waiting() {
        let lock = Arc::new(CompileLock::new());
        let holder = lock.acquire(&Cancellation::new(), || {}).unwrap();
        let cancel = Cancellation::new();
        let waited = std::thread::scope(|s| {
            let handle = s.spawn(|| {
                let t = Instant::now();
                let r = lock.acquire(&cancel, || {});
                (r.is_err(), t.elapsed())
            });
            std::thread::sleep(Duration::from_millis(60));
            cancel.cancel();
            handle.join().unwrap()
        });
        drop(holder);
        assert!(waited.0, "the waiter must give up when cancelled");
        assert!(waited.1 < Duration::from_secs(5));
    }

    #[test]
    fn on_wait_runs_only_when_the_lock_is_busy() {
        let lock = CompileLock::new();
        let cancel = Cancellation::new();
        let mut ran_free = false;
        drop(lock.acquire(&cancel, || ran_free = true).unwrap());
        assert!(!ran_free, "a free lock must not report waiting");

        let holder = lock.acquire(&cancel, || {}).unwrap();
        let waits = AtomicUsize::new(0);
        std::thread::scope(|s| {
            s.spawn(|| {
                let g = lock
                    .acquire(&cancel, || {
                        waits.fetch_add(1, Ordering::SeqCst);
                    })
                    .unwrap();
                drop(g);
            });
            std::thread::sleep(Duration::from_millis(80));
            drop(holder);
        });
        assert_eq!(waits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_poisoned_lock_recovers() {
        let lock = CompileLock::new();
        let cancel = Cancellation::new();
        let result = std::thread::scope(|s| {
            s.spawn(|| {
                let _g = lock.acquire(&cancel, || {}).unwrap();
                panic!("a compile panicked while holding the lock");
            })
            .join()
        });
        assert!(result.is_err());
        assert!(lock.inner.is_poisoned());
        assert!(lock.acquire(&cancel, || {}).is_ok());
    }
}
