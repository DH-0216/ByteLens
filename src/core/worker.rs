//! Run a job in the background and send results back.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

/// Dropping the worker asks the job to stop.
pub struct Worker<T> {
    pub messages: Receiver<T>,
    cancel: Arc<AtomicBool>,
}

impl<T: Send + 'static> Worker<T> {
    /// `wake` runs after every message so the UI can repaint.
    pub fn spawn(
        wake: impl Fn() + Send + 'static,
        job: impl FnOnce(&AtomicBool, &dyn Fn(T)) + Send + 'static,
    ) -> Self {
        let (sender, messages) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::spawn(move || {
            job(&flag, &|message| {
                // The receiver is gone only when nobody wants the result.
                let _ = sender.send(message);
                wake();
            });
        });
        Self { messages, cancel }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl<T> Drop for Worker<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
