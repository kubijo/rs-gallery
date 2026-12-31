//! Threads to draw on that can be waited for.

use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Mutex, PoisonError,
        mpsc::{self, Sender},
    },
    thread::{self, JoinHandle, ThreadId},
};

type Job = Box<dyn FnOnce() + Send>;

/// One for each thread that asks for something to be run.
///
/// `libtest_mimic` goes on once its own are out of tests,
/// though what scenes keep in thread locals may still be dropping.
/// A process that exits meanwhile unloads the graphics driver,
/// and a drop that calls into it crashes.
#[derive(Default)]
pub(super) struct Threads(Mutex<HashMap<ThreadId, Running>>);

struct Running {
    jobs: Sender<Job>,
    thread: JoinHandle<()>,
}

impl Running {
    fn start() -> Self {
        let (jobs, asked) = mpsc::channel::<Job>();
        let thread = thread::spawn(move || asked.into_iter().for_each(|job| job()));
        Self { jobs, thread }
    }
}

impl Threads {
    /// What `work` returns, run on the calling thread's own of these.
    ///
    /// # Errors
    /// With what it panicked with.
    pub(super) fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> thread::Result<T> {
        let (done, result) = mpsc::channel();
        let job = move || {
            let came_to = catch_unwind(AssertUnwindSafe(work));
            done.send(came_to).expect("waited for below");
        };
        let mut running = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        running
            .entry(thread::current().id())
            .or_insert_with(Running::start)
            .jobs
            .send(Box::new(job))
            .expect("it runs until it is joined");
        drop(running);
        result.recv().expect("a job always answers")
    }

    /// Wait until each has ended, its thread locals dropped.
    pub(super) fn join(&self) {
        let mut running = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for (_, Running { jobs, thread }) in running.drain() {
            drop(jobs);
            thread.join().expect("it catches what its jobs panic with");
        }
    }
}
