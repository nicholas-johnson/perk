//! Runs a backend's futures for the synchronous [`SessionStore`](super::SessionStore) API.
//!
//! The request context reads and writes sessions synchronously. A backend that
//! talks to a server is async. The bridge owns a thread with a single-threaded
//! Tokio runtime; each call is spawned there and the caller waits for its
//! answer. Because the backend never runs on the caller's runtime, waiting
//! can't deadlock it, even when that runtime has one thread.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::sync::mpsc;

type Job = Pin<Box<dyn Future<Output = ()> + Send>>;

pub(crate) struct Bridge {
    jobs: mpsc::UnboundedSender<Job>,
}

impl Bridge {
    /// Starts the thread. It stops once the last store clone using it is dropped.
    pub(crate) fn start() -> Self {
        let (jobs, mut queue) = mpsc::unbounded_channel::<Job>();
        std::thread::Builder::new()
            .name("rustkit-sessions".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("rustkit: couldn't start the session runtime");
                runtime.block_on(async move {
                    while let Some(job) = queue.recv().await {
                        tokio::spawn(job);
                    }
                });
            })
            .expect("rustkit: couldn't start the session thread");
        Self { jobs }
    }

    pub(crate) fn run<T: Send + 'static>(&self, fut: impl Future<Output = T> + Send + 'static) -> T {
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        let job: Job = Box::pin(async move {
            let _ = reply.send(fut.await);
        });
        self.jobs
            .send(job)
            .unwrap_or_else(|_| panic!("rustkit: the session thread has stopped"));
        let wait = move || answer.recv().expect("rustkit: the session thread has stopped");
        match Handle::try_current().map(|h| h.runtime_flavor()) {
            // Lets the runtime move this worker's other tasks elsewhere while
            // we wait.
            Ok(RuntimeFlavor::MultiThread) => tokio::task::block_in_place(wait),
            _ => wait(),
        }
    }
}

/// Runs a future that is known never to wait (the built-in backends).
pub(crate) fn poll_ready<T>(fut: impl Future<Output = T>) -> T {
    let mut fut = std::pin::pin!(fut);
    match fut.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("built-in session backends answer immediately"),
    }
}
