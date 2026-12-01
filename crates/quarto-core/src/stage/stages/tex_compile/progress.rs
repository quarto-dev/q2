/*
 * stage/stages/tex_compile/progress.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 6.7 of the TeX output epic.
 */

//! [`TexProgress`], the q2-side progress type, and the observer that maps the crate's events
//! onto it.
//!
//! `q2 render` prints the progress as log lines, in the wording Quarto 1 uses ("updating
//! tlmgr", "updating existing packages", "installing package ..."). Plan 8.3 serves the same
//! type to the preview.

use std::fmt;
use std::sync::Arc;

use tinytex::{Event, Observer};

/// A progress report from a TeX compile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TexProgress {
    /// Another build holds the compile lock; this one waits its turn.
    Waiting,
    /// The lock came free after a [`TexProgress::Waiting`]: this build now holds it and starts.
    /// Reported only after a wait, so a build that never waited reports nothing extra.
    Resumed,
    /// An event from the `tinytex` crate.
    Event(Event),
}

impl From<Event> for TexProgress {
    fn from(e: Event) -> Self {
        TexProgress::Event(e)
    }
}

impl fmt::Display for TexProgress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TexProgress::Waiting => f.write_str("waiting for another build"),
            TexProgress::Resumed => f.write_str("starting the build"),
            TexProgress::Event(Event::UpdatingPackages) => {
                f.write_str("updating existing packages")
            }
            TexProgress::Event(Event::PackagesInstalled { names }) => {
                write!(f, "installed package(s): {}", names.join(", "))
            }
            TexProgress::Event(Event::InstallingHyphenation { file }) => {
                write!(f, "installing hyphenation: {file}")
            }
            TexProgress::Event(e) => write!(f, "{e}"),
        }
    }
}

/// An [`Observer`] that forwards every event, as a [`TexProgress`], to a callback.
pub struct ProgressObserver<F: Fn(TexProgress) + Send + Sync> {
    sink: F,
}

impl<F: Fn(TexProgress) + Send + Sync> ProgressObserver<F> {
    pub fn new(sink: F) -> Self {
        Self { sink }
    }
}

impl<F: Fn(TexProgress) + Send + Sync> Observer for ProgressObserver<F> {
    fn event(&self, e: &Event) {
        (self.sink)(TexProgress::Event(e.clone()));
    }
}

/// A shareable receiver of [`TexProgress`] reports: what a host (the preview server, plan 8.3)
/// hands the compile to hear about it. Cloning shares the one callback.
#[derive(Clone)]
pub struct TexProgressSink(Arc<dyn Fn(TexProgress) + Send + Sync>);

impl TexProgressSink {
    pub fn new(f: impl Fn(TexProgress) + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    pub fn report(&self, p: TexProgress) {
        (self.0)(p);
    }
}

impl fmt::Debug for TexProgressSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TexProgressSink(..)")
    }
}

/// The level of a report's log line: a failure is a `warn`, which the default verbosity shows
/// (`quarto=warn`); the rest of the progress is `info`.
fn progress_level(p: &TexProgress) -> tracing::Level {
    match p {
        TexProgress::Event(Event::SearchFailed { .. } | Event::InstallFailed { .. }) => {
            tracing::Level::WARN
        }
        _ => tracing::Level::INFO,
    }
}

/// The sink `q2 render` uses: one `tracing` line per report.
pub fn log_progress(p: TexProgress) {
    if progress_level(&p) == tracing::Level::WARN {
        tracing::warn!(target: "quarto::tex", "{p}");
    } else {
        tracing::info!(target: "quarto::tex", "{p}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn waiting_has_its_own_line() {
        assert_eq!(
            TexProgress::Waiting.to_string(),
            "waiting for another build"
        );
    }

    #[test]
    fn quarto_one_wording_for_install_progress() {
        assert_eq!(
            TexProgress::Event(Event::UpdatingPackages).to_string(),
            "updating existing packages"
        );
        assert_eq!(
            TexProgress::Event(Event::UpdatingTlmgr).to_string(),
            "updating tlmgr"
        );
        let p = TexProgress::Event(Event::InstallingPackage {
            name: "booktabs".into(),
            index: 1,
            of: 2,
        });
        assert!(p.to_string().starts_with("installing package booktabs"));
        let done = TexProgress::Event(Event::PackagesInstalled {
            names: vec!["a".into(), "b".into()],
        });
        assert_eq!(done.to_string(), "installed package(s): a, b");
    }

    #[test]
    fn failures_are_logged_at_warn_and_progress_at_info() {
        let failed = TexProgress::Event(Event::InstallFailed {
            names: vec!["lipsum".into()],
            cause: tinytex::InstallCause::NoWritePermission,
        });
        assert_eq!(progress_level(&failed), tracing::Level::WARN);
        assert!(failed.to_string().contains("could not install lipsum"));
        let search = TexProgress::Event(Event::SearchFailed {
            term: tinytex::log::SearchTerm::File("lipsum.sty".into()),
            message: "tlmgr failed".into(),
        });
        assert_eq!(progress_level(&search), tracing::Level::WARN);
        assert!(search.to_string().contains("could not search for"));
        let running = TexProgress::Event(Event::RunningEngine { run: 1 });
        assert_eq!(progress_level(&running), tracing::Level::INFO);
        assert_eq!(progress_level(&TexProgress::Waiting), tracing::Level::INFO);
    }

    #[test]
    fn the_observer_forwards_events() {
        let seen = Mutex::new(Vec::new());
        let obs = ProgressObserver::new(|p| seen.lock().unwrap().push(p));
        obs.event(&Event::RunningEngine { run: 2 });
        assert_eq!(
            *seen.lock().unwrap(),
            vec![TexProgress::Event(Event::RunningEngine { run: 2 })]
        );
    }
}
