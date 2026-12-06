//! Single-threaded formatting worker for immutable block snapshots.

use anyhow::{bail, Context, Result};
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use wisp_format::{
    CancellationToken, CharSelection, FormatError, FormatOutcome, FormatRequest, FormatStyle,
    FormatterRegistry,
};

/// Identity and model versions captured when formatting starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FormatToken {
    pub(crate) request_id: u64,
    pub(crate) block_id: String,
    pub(crate) block_revision: u64,
    pub(crate) language_revision: u64,
    pub(crate) style: FormatStyle,
}

/// Complete immutable input owned by the worker.
#[derive(Debug, Clone)]
pub(crate) struct FormatJob {
    pub(crate) token: FormatToken,
    pub(crate) request: FormatRequest,
    pub(crate) cancel: CancellationToken,
}

/// Result returned to the event-loop thread.
#[derive(Debug)]
pub(crate) struct FormatCompletion {
    pub(crate) token: FormatToken,
    pub(crate) source: std::sync::Arc<str>,
    pub(crate) selection: CharSelection,
    pub(crate) result: std::result::Result<FormatOutcome, FormatError>,
}

#[derive(Default)]
struct WorkerState {
    pending: Option<FormatJob>,
    completed: Option<FormatCompletion>,
    shutdown: bool,
}

impl WorkerState {
    fn replace_pending(&mut self, job: FormatJob) {
        if let Some(previous) = self.pending.replace(job) {
            previous.cancel.cancel();
        }
    }

    fn publish(&mut self, completion: FormatCompletion) {
        self.completed = Some(completion);
    }
}

type SharedState = Arc<(Mutex<WorkerState>, Condvar)>;

fn lock_state(state: &Mutex<WorkerState>) -> MutexGuard<'_, WorkerState> {
    match state.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn wait_for_job<'a>(
    ready: &Condvar,
    guard: MutexGuard<'a, WorkerState>,
) -> MutexGuard<'a, WorkerState> {
    match ready.wait(guard) {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// A bounded latest-wins formatter with one running, one pending, and one completed slot.
pub(crate) struct FormatWorker {
    state: SharedState,
    handle: Option<JoinHandle<()>>,
    active: Option<(u64, CancellationToken)>,
}

impl FormatWorker {
    pub(crate) fn new(wake: impl Fn() + Send + 'static) -> Result<Self> {
        let state = Arc::new((Mutex::new(WorkerState::default()), Condvar::new()));
        let worker_state = Arc::clone(&state);
        let handle = thread::Builder::new()
            .name("wisp-format".into())
            .spawn(move || {
                let registry = FormatterRegistry::default();
                loop {
                    let job = {
                        let (state, ready) = &*worker_state;
                        let mut state = lock_state(state);
                        loop {
                            if state.shutdown {
                                return;
                            }
                            if let Some(job) = state.pending.take() {
                                break job;
                            }
                            state = wait_for_job(ready, state);
                        }
                    };
                    let source = job.request.text.clone();
                    let selection = job.request.selection;
                    let result = panic::catch_unwind(AssertUnwindSafe(|| {
                        registry.format(&job.request, &job.cancel)
                    }))
                    .unwrap_or(Err(FormatError::ProviderFailed));
                    let completion = FormatCompletion {
                        token: job.token,
                        source,
                        selection,
                        result,
                    };
                    let (state, _) = &*worker_state;
                    let mut state = lock_state(state);
                    if state.shutdown {
                        return;
                    }
                    // Completion delivery is also latest-wins, so stale full-text
                    // snapshots cannot accumulate while the event loop is busy.
                    state.publish(completion);
                    drop(state);
                    wake();
                }
            })
            .context("failed to start the format worker")?;
        Ok(Self {
            state,
            handle: Some(handle),
            active: None,
        })
    }

    #[cfg(test)]
    pub(crate) fn is_busy(&self) -> bool {
        self.active.is_some()
    }

    /// Submit the newest request, cancelling the running job and replacing any pending job.
    pub(crate) fn submit(&mut self, job: FormatJob) -> Result<()> {
        if self.handle.as_ref().is_none_or(JoinHandle::is_finished) {
            bail!("format worker has stopped");
        }
        if let Some((_, cancel)) = self.active.take() {
            cancel.cancel();
        }
        let request_id = job.token.request_id;
        let cancel = job.cancel.clone();
        let (state, ready) = &*self.state;
        let mut state = lock_state(state);
        if state.shutdown {
            bail!("format worker has stopped");
        }
        state.replace_pending(job);
        drop(state);
        ready.notify_one();
        self.active = Some((request_id, cancel));
        Ok(())
    }

    pub(crate) fn try_complete(&mut self) -> Result<Vec<FormatCompletion>> {
        let (state, _) = &*self.state;
        let completions: Vec<_> = lock_state(state).completed.take().into_iter().collect();
        if let Some((request_id, _)) = self.active.as_ref() {
            if completions
                .iter()
                .any(|completion| completion.token.request_id == *request_id)
            {
                self.active = None;
            }
        }
        if self.handle.as_ref().is_some_and(JoinHandle::is_finished) {
            bail!("format worker stopped unexpectedly");
        }
        Ok(completions)
    }

    pub(crate) fn cancel(&mut self) {
        if let Some((_, cancel)) = self.active.take() {
            cancel.cancel();
        }
        let (state, _) = &*self.state;
        if let Some(pending) = lock_state(state).pending.take() {
            pending.cancel.cancel();
        }
    }

    pub(crate) fn finish(&mut self) -> Result<Vec<FormatCompletion>> {
        self.cancel();
        let (state, ready) = &*self.state;
        lock_state(state).shutdown = true;
        ready.notify_all();
        if let Some(handle) = self.handle.take() {
            handle
                .join()
                .map_err(|_| anyhow::anyhow!("format worker panicked"))?;
        }
        Ok(lock_state(state).completed.take().into_iter().collect())
    }
}

impl Drop for FormatWorker {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use wisp_format::{CharSelection, FormatScope, FormatStyle, LanguageOrigin};
    use wisp_syntax::Language;

    fn job(request_id: u64, text: &str) -> FormatJob {
        FormatJob {
            token: FormatToken {
                request_id,
                block_id: "block".into(),
                block_revision: 1,
                language_revision: 1,
                style: FormatStyle::default(),
            },
            request: FormatRequest {
                language: Language::Json,
                language_origin: LanguageOrigin::Manual,
                raw_language_hint: Some(Arc::from("json")),
                text: Arc::from(text),
                selection: CharSelection::caret(0),
                scope: FormatScope::WholeBlock,
                style: FormatStyle::default(),
            },
            cancel: CancellationToken::default(),
        }
    }

    fn wait(worker: &mut FormatWorker) -> Result<Vec<FormatCompletion>> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let completions = worker.try_complete()?;
            if !completions.is_empty() {
                return Ok(completions);
            }
            if Instant::now() >= deadline {
                bail!("format worker did not finish");
            }
            thread::yield_now();
        }
    }

    #[test]
    fn worker_returns_snapshot_identity_and_result() -> Result<()> {
        let mut worker = FormatWorker::new(|| {})?;
        worker.submit(job(7, "{\"a\":1}"))?;
        let completions = wait(&mut worker)?;
        assert_eq!(completions.len(), 1);
        assert_eq!(completions[0].token.request_id, 7);
        assert_eq!(completions[0].source.as_ref(), "{\"a\":1}");
        assert!(matches!(
            completions[0].result,
            Ok(FormatOutcome::Changed { .. })
        ));
        assert!(!worker.is_busy());
        Ok(())
    }

    #[test]
    fn newer_submission_cancels_or_supersedes_older_result() -> Result<()> {
        let mut worker = FormatWorker::new(|| {})?;
        worker.submit(job(1, "{\"old\":1}"))?;
        worker.submit(job(2, "{\"new\":2}"))?;
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut completions = Vec::new();
        while Instant::now() < deadline && worker.is_busy() {
            completions.extend(worker.try_complete()?);
            thread::yield_now();
        }
        completions.extend(worker.try_complete()?);
        assert!(completions
            .iter()
            .any(|result| result.token.request_id == 2));
        assert!(!worker.is_busy());
        Ok(())
    }

    #[test]
    fn pending_slot_retains_only_the_latest_snapshot() {
        let first = job(1, "{\"first\":1}");
        let first_cancel = first.cancel.clone();
        let second = job(2, "{\"second\":2}");
        let second_cancel = second.cancel.clone();
        let third = job(3, "{\"third\":3}");
        let mut state = WorkerState::default();

        state.replace_pending(first);
        state.replace_pending(second);
        state.replace_pending(third);

        assert!(first_cancel.is_cancelled());
        assert!(second_cancel.is_cancelled());
        assert_eq!(
            state
                .pending
                .as_ref()
                .map(|pending| pending.token.request_id),
            Some(3)
        );
    }

    #[test]
    fn completion_slot_retains_only_the_latest_snapshot() {
        let completion = |request_id, source: &'static str| FormatCompletion {
            token: FormatToken {
                request_id,
                block_id: "block".into(),
                block_revision: 1,
                language_revision: 1,
                style: FormatStyle::default(),
            },
            source: Arc::from(source),
            selection: CharSelection::caret(0),
            result: Err(FormatError::Cancelled),
        };
        let mut state = WorkerState::default();

        state.publish(completion(1, "old"));
        state.publish(completion(2, "latest"));

        let Some(latest) = state.completed.as_ref() else {
            panic!("latest completion should exist");
        };
        assert_eq!(latest.token.request_id, 2);
        assert_eq!(latest.source.as_ref(), "latest");
    }
}
