//! The thread a session lives on.

use crate::session::Session;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Sender, channel};

type Job = Box<dyn FnOnce(&mut Session) + Send>;

/// Sends work to a document's thread. Dropping it ends the thread once its work is done, so a
/// save under way is never cut short by closing the tab.
pub struct Handle {
    jobs: Sender<Job>,
}

impl Handle {
    /// Open on a new thread. `opened` is called there with the session, or why it didn't open.
    pub fn open<E: Send + 'static>(
        open: impl FnOnce() -> Result<Session, E> + Send + 'static,
        opened: impl FnOnce(Result<&mut Session, E>) + Send + 'static,
    ) -> Handle {
        let (jobs, todo) = channel::<Job>();
        std::thread::Builder::new()
            .name("document".into())
            .stack_size(16 << 20)
            .spawn(move || {
                let mut session = match open() {
                    Ok(s) => s,
                    Err(e) => return opened(Err(e)),
                };
                opened(Ok(&mut session));
                for job in todo {
                    // A fault in one job must not take the unsaved edits of the document with it.
                    let _ = catch_unwind(AssertUnwindSafe(|| job(&mut session)));
                }
                drop(session);
                // The window lets go of its last pages a little later. Then what the document
                // took goes back to the system, which it wouldn't on its own.
                std::thread::sleep(std::time::Duration::from_secs(2));
                reader_core::trim_caches(false);
            })
            .expect("a thread for the document");
        Handle { jobs }
    }

    /// Run `job` after the ones already sent. False when the document's thread has ended.
    pub fn send(&self, job: impl FnOnce(&mut Session) + Send + 'static) -> bool {
        self.jobs.send(Box::new(job)).is_ok()
    }
}
