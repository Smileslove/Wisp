//! Owned save jobs and one serialized background writer. The renderer never leaves
//! the event-loop thread; only core snapshots and configuration cross this boundary.

use anyhow::{bail, Context, Result};
use jotray_core::{Config, SaveStats, Storage, WorkspaceSave};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

/// Versions captured with a save, used to preserve edits made while I/O is in flight.
#[derive(Debug, Clone)]
pub struct SaveToken {
    pub(crate) model_revision: u64,
    pub(crate) config_revision: u64,
    pub(crate) block_revisions: HashMap<String, u64>,
    pub(crate) document_revisions: HashMap<String, u64>,
    pub(crate) removed_block_ids: HashSet<String>,
}

/// An immutable, owned snapshot containing only changed bodies and small metadata.
pub struct PendingSave {
    pub(crate) storage: Storage,
    pub(crate) workspace: Option<WorkspaceSave>,
    pub(crate) config: Option<(Config, PathBuf)>,
    pub(crate) token: SaveToken,
}

impl PendingSave {
    /// Write all requested files. No clean state is assumed on partial failure.
    pub fn write(self) -> SaveCompletion {
        let result = (|| -> Result<SaveStats> {
            let stats = match &self.workspace {
                Some(workspace) => self
                    .storage
                    .write_save(workspace)
                    .context("failed to save workspace")?,
                None => SaveStats {
                    blocks_written: 0,
                    bytes_written: 0,
                },
            };
            if let Some((config, path)) = &self.config {
                config
                    .save_to_file(path)
                    .context("failed to save configuration")?;
            }
            Ok(stats)
        })()
        .map_err(|error| format!("{error:#}"));
        SaveCompletion {
            token: self.token,
            result,
        }
    }
}

/// Result and captured versions returned by the writer.
#[derive(Debug)]
pub struct SaveCompletion {
    pub(crate) token: SaveToken,
    /// Aggregate content write statistics, or the complete error chain.
    pub result: std::result::Result<SaveStats, String>,
}

/// A single writer with at most one submitted job. Later edits stay in the model
/// until completion, then the next snapshot coalesces all intervening changes.
pub(crate) struct SaveWorker {
    sender: Option<Sender<PendingSave>>,
    receiver: Receiver<SaveCompletion>,
    handle: Option<JoinHandle<()>>,
    busy: bool,
}

impl SaveWorker {
    pub(crate) fn new(wake: impl Fn() + Send + 'static) -> Result<Self> {
        let (sender, jobs) = mpsc::channel::<PendingSave>();
        let (completed, receiver) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("jotray-save".into())
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let completion = job.write();
                    if completed.send(completion).is_err() {
                        break;
                    }
                    wake();
                }
            })
            .context("failed to start the save worker")?;
        Ok(Self {
            sender: Some(sender),
            receiver,
            handle: Some(handle),
            busy: false,
        })
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.busy
    }

    pub(crate) fn submit(&mut self, save: PendingSave) -> Result<()> {
        if self.busy {
            bail!("a save is already in flight");
        }
        self.sender
            .as_ref()
            .context("save worker has stopped")?
            .send(save)
            .map_err(|_| anyhow::anyhow!("save worker disconnected"))?;
        self.busy = true;
        Ok(())
    }

    pub(crate) fn try_complete(&mut self) -> Result<Option<SaveCompletion>> {
        match self.receiver.try_recv() {
            Ok(completion) => {
                self.busy = false;
                Ok(Some(completion))
            }
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) if self.busy => {
                bail!("save worker stopped before reporting completion")
            }
            Err(mpsc::TryRecvError::Disconnected) => Ok(None),
        }
    }

    /// Drain the writer before any final synchronous write, so an older snapshot
    /// cannot overwrite newer content during shutdown.
    pub(crate) fn finish(&mut self) -> Result<Vec<SaveCompletion>> {
        self.sender.take();
        if let Some(handle) = self.handle.take() {
            handle
                .join()
                .map_err(|_| anyhow::anyhow!("save worker panicked"))?;
        }
        self.busy = false;
        Ok(self.receiver.try_iter().collect())
    }
}

impl Drop for SaveWorker {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PersistentSession;
    use tempfile::TempDir;

    #[test]
    fn drain_old_worker_before_final_write_preserves_latest_edit() -> Result<()> {
        let directory = TempDir::new()?;
        let mut session = PersistentSession::load(Some(directory.path()))?;
        session.model.insert("old")?;
        let mut worker = SaveWorker::new(|| {})?;
        worker.submit(session.prepare_save()?.context("missing save")?)?;
        session.model.insert(" + new")?;
        for completion in worker.finish()? {
            session.complete_save(&completion)?;
        }
        assert!(session.needs_save());
        session.save()?;
        assert_eq!(
            PersistentSession::load(Some(directory.path()))?
                .model
                .editor()?
                .get_content(),
            "old + new"
        );
        Ok(())
    }
}
