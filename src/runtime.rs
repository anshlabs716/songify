//! Bridge between the tokio runtime (HTTP) and the GLib main context (GTK).
//!
//! GTK widgets are `!Send`, so they may only be touched on the thread that
//! owns the default [`glib::MainContext`]. Spotify calls are `Send` futures
//! that want a tokio reactor. This module joins the two:
//!
//! * [`TaskRunner::spawn`] runs a future on the embedded tokio runtime,
//! * then hands the result back to the GLib main context, where the callback
//!   is free to touch widgets.
//!
//! The reverse direction — a GTK-triggered action that must run off the UI
//! thread — is [`TaskRunner::block_on_api`], used only for synchronous
//! one-shots such as reading settings from disk.

use std::future::Future;
use std::sync::Arc;

use crate::error::SongifyError;

/// Shared handle to the async runtime.
pub type SharedRunner = Arc<TaskRunner>;

/// Owns the tokio runtime and provides the GLib hand-off.
pub struct TaskRunner {
    runtime: tokio::runtime::Runtime,
}

impl TaskRunner {
    /// Build the multi-threaded runtime used for all network I/O.
    pub fn new() -> Result<Self, SongifyError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .thread_name("songify-net")
            .enable_all()
            .build()
            .map_err(|e| SongifyError::Config(format!("could not start async runtime: {e}")))?;
        Ok(Self { runtime })
    }

    /// Run `future` on the tokio runtime, then invoke `on_done` on the GLib
    /// main context with its result.
    ///
    /// `on_done` may freely mutate GTK widgets because it always executes on
    /// the UI thread. Errors are delivered rather than panicking, so a failed
    /// API call becomes a toast instead of a crash.
    pub fn spawn<F, T, C>(&self, future: F, on_done: C)
    where
        F: Future<Output = Result<T, SongifyError>> + Send + 'static,
        T: Send + 'static,
        C: FnOnce(Result<T, SongifyError>) + 'static,
    {
        let handle = self.runtime.spawn(future);

        // glib's spawn_local runs on the default main context (the GTK thread)
        // and is !Send, which is exactly what widget access requires.
        glib::spawn_future_local(async move {
            let result = match handle.await {
                Ok(inner) => inner,
                Err(join_error) if join_error.is_cancelled() => {
                    Err(SongifyError::Config("task cancelled".into()))
                }
                Err(join_error) => Err(SongifyError::Config(format!("task failed: {join_error}"))),
            };
            on_done(result);
        });
    }

    /// Spawn a fire-and-forget task with no result delivery.
    pub fn spawn_void<F>(&self, future: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.runtime.spawn(future);
    }

    /// Run a future to completion on the tokio runtime, blocking the caller.
    ///
    /// Only safe off the GTK main context — calling it there would deadlock
    /// the UI. Used during startup, before the main loop runs.
    pub fn block_on<F>(&self, future: F) -> F::Output
    where
        F: Future,
    {
        self.runtime.block_on(future)
    }

    /// Schedule `task` on the GLib main context after `delay_ms`.
    ///
    /// Returns the source id so callers can cancel it (e.g. when a newer
    /// search supersedes the pending one).
    pub fn schedule_ms(delay_ms: u32, task: impl FnOnce() + 'static) -> glib::SourceId {
        glib::timeout_add_local_once(std::time::Duration::from_millis(u64::from(delay_ms)), task)
    }

    /// Schedule a repeating `task` on the GLib main context.
    ///
    /// Used by the playback position poller. Returning `ControlFlow::Continue`
    /// keeps it alive; the returned source id cancels it.
    pub fn schedule_interval(
        delay_ms: u32,
        task: impl Fn() -> glib::ControlFlow + 'static,
    ) -> glib::SourceId {
        glib::timeout_add_local(std::time::Duration::from_millis(u64::from(delay_ms)), task)
    }
}

impl Default for TaskRunner {
    fn default() -> Self {
        Self::new().expect("could not start the async runtime")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// These tests exercise the tokio side only; the GLib hand-off requires a
    /// running main context, which the GTK integration tests cover instead.
    #[test]
    fn runner_executes_a_future_to_completion() {
        let runner = TaskRunner::new().expect("runtime");
        let value = runner.block_on(async { 6 * 7 });
        assert_eq!(value, 42);
    }

    #[test]
    fn runner_can_perform_async_work() {
        let runner = TaskRunner::new().expect("runtime");
        let value = runner.block_on(async {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            "done"
        });
        assert_eq!(value, "done");
    }

    #[test]
    fn spawn_void_runs_the_task() {
        let runner = TaskRunner::new().expect("runtime");
        let (tx, rx) = mpsc::channel();
        runner.spawn_void(async move {
            let _ = tx.send(1);
        });
        // block_on drives the runtime to idle; by the time it returns the
        // spawned task has either run or been scheduled, so poll briefly.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut got = None;
        while std::time::Instant::now() < deadline {
            if let Ok(v) = rx.try_recv() {
                got = Some(v);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(got, Some(1), "spawned task never ran");
    }

    #[test]
    fn multiple_runners_are_independent() {
        let a = TaskRunner::new().expect("a");
        let b = TaskRunner::new().expect("b");
        assert_eq!(a.block_on(async { 1 }), 1);
        assert_eq!(b.block_on(async { 2 }), 2);
    }

    #[test]
    fn schedule_ms_returns_a_source_id() {
        // Without a running main context the callback never fires, but
        // scheduling itself must not panic.
        let id = TaskRunner::schedule_ms(10_000, || {});
        id.remove();
    }

    #[test]
    fn schedule_interval_returns_a_source_id() {
        let id = TaskRunner::schedule_interval(10_000, || glib::ControlFlow::Break);
        id.remove();
    }
}
