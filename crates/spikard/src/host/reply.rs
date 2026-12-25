use super::{HostFailure, lock};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, ready};
use tokio::sync::oneshot;

type Outcome<T> = Result<T, HostFailure>;
type CancelCallback = Box<dyn FnOnce() + Send>;

/// Whether the server still waits for the answer.
enum Waiting {
    /// It does, and these run when it stops.
    Yes(Vec<CancelCallback>),
    /// It has the answer.
    Answered,
    /// The client has gone, or the request timed out.
    Cancelled,
}

struct CancelState(Mutex<Waiting>);

impl CancelState {
    fn cancel(&self) {
        let previous = {
            let mut waiting = lock(&self.0);
            if !matches!(*waiting, Waiting::Yes(_)) {
                return;
            }
            std::mem::replace(&mut *waiting, Waiting::Cancelled)
        };
        // ~keep Outside the lock: a callback may ask whether the call is cancelled.
        if let Waiting::Yes(callbacks) = previous {
            for callback in callbacks {
                callback();
            }
        }
    }

    fn finish(&self) {
        let previous = std::mem::replace(&mut *lock(&self.0), Waiting::Answered);
        // ~keep Outside the lock: a callback can own a host value whose release runs host code.
        drop(previous);
    }

    fn on_cancel(&self, callback: CancelCallback) {
        let run_now = {
            let mut waiting = lock(&self.0);
            match &mut *waiting {
                Waiting::Yes(callbacks) => {
                    callbacks.push(callback);
                    return;
                }
                Waiting::Answered => false,
                Waiting::Cancelled => true,
            }
        };
        if run_now {
            callback();
        }
    }
}

/// The host side of one call: it takes one answer, from any thread
///
/// No method blocks or takes a lock of the host. A `Reply` that is dropped without an answer answers
/// [`HostFailure::Abandoned`].
#[cfg_attr(alef, alef(skip))]
pub struct Reply<T> {
    sender: Mutex<Option<oneshot::Sender<Outcome<T>>>>,
    cancel: Arc<CancelState>,
}

impl<T: Send + 'static> Reply<T> {
    /// Create a reply and the future of its answer.
    #[must_use]
    pub fn channel() -> (Self, HostCall<T>) {
        let (sender, receiver) = oneshot::channel();
        let cancel = Arc::new(CancelState(Mutex::new(Waiting::Yes(Vec::new()))));
        let reply = Self {
            sender: Mutex::new(Some(sender)),
            cancel: Arc::clone(&cancel),
        };
        (reply, HostCall { receiver, cancel })
    }

    /// Answer with a value.
    ///
    /// Returns `false` when the value was not taken, because the call already has an answer or is cancelled.
    pub fn resolve(&self, value: T) -> bool {
        self.answer(Ok(value))
    }

    /// Answer with a failure.
    ///
    /// Returns `false` when the failure was not taken, because the call already has an answer or is cancelled.
    pub fn fail(&self, failure: HostFailure) -> bool {
        self.answer(Err(failure))
    }

    /// Whether the client has gone or the request timed out before the server had the answer
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        let waiting = lock(&self.cancel.0);
        let cancelled = matches!(*waiting, Waiting::Cancelled);
        drop(waiting);
        cancelled
    }

    /// Run `callback` once when the call is cancelled, or now if it already is.
    ///
    /// It is dropped without a run when the server has the answer. It runs on the thread that cancels the call,
    /// usually a worker of the runtime, so it must not block.
    pub fn on_cancel(&self, callback: impl FnOnce() + Send + 'static) {
        self.cancel.on_cancel(Box::new(callback));
    }

    fn answer(&self, outcome: Outcome<T>) -> bool {
        let sender = lock(&self.sender).take();
        sender.is_some_and(|sender| sender.send(outcome).is_ok())
    }
}

/// The future of the answer to one call into the host
///
/// Dropping it before it has the answer cancels the call. A request timeout and a lost client both do that.
#[must_use = "dropping the call cancels it"]
#[cfg_attr(alef, alef(skip))]
pub struct HostCall<T> {
    receiver: oneshot::Receiver<Outcome<T>>,
    cancel: Arc<CancelState>,
}

impl<T> Future for HostCall<T> {
    type Output = Result<T, HostFailure>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let answer = ready!(Pin::new(&mut this.receiver).poll(cx));
        this.cancel.finish();
        Poll::Ready(answer.unwrap_or(Err(HostFailure::Abandoned)))
    }
}

impl<T> Drop for HostCall<T> {
    fn drop(&mut self) {
        // ~keep Close first: a callback that answers must learn that nobody takes the answer.
        self.receiver.close();
        self.cancel.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spikard_core::HostException;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn counter() -> (Arc<AtomicUsize>, impl FnOnce() + Send + 'static) {
        let runs = Arc::new(AtomicUsize::new(0));
        let callback = {
            let runs = Arc::clone(&runs);
            move || {
                runs.fetch_add(1, Ordering::SeqCst);
            }
        };
        (runs, callback)
    }

    #[tokio::test]
    async fn an_answer_from_another_thread_ends_the_call() {
        let (reply, call) = Reply::channel();
        let host = std::thread::spawn(move || reply.resolve(7));

        assert_eq!(call.await.expect("an answer"), 7);
        assert!(host.join().expect("host thread"));
    }

    #[tokio::test]
    async fn only_the_first_answer_counts() {
        let (reply, call) = Reply::channel();

        assert!(reply.resolve(1));
        assert!(!reply.resolve(2));
        assert!(!reply.fail(HostFailure::Abandoned));
        assert_eq!(call.await.expect("an answer"), 1);
    }

    #[tokio::test]
    async fn a_failure_ends_the_call() {
        let (reply, call) = Reply::<()>::channel();
        let exception = HostException {
            type_name: "KeyError".to_string(),
            message: "'id'".to_string(),
        };

        assert!(reply.fail(exception.clone().into()));
        assert!(matches!(call.await, Err(HostFailure::Exception(found)) if found == exception));
    }

    #[tokio::test]
    async fn a_dropped_reply_abandons_the_call() {
        let (reply, call) = Reply::<()>::channel();
        drop(reply);

        assert!(matches!(call.await, Err(HostFailure::Abandoned)));
    }

    #[test]
    fn dropping_the_call_runs_each_callback_once() {
        let (reply, call) = Reply::<()>::channel();
        let (early_runs, early) = counter();
        reply.on_cancel(early);
        assert!(!reply.is_cancelled());
        assert_eq!(early_runs.load(Ordering::SeqCst), 0);

        drop(call);

        assert!(reply.is_cancelled());
        assert_eq!(early_runs.load(Ordering::SeqCst), 1);
        let (late_runs, late) = counter();
        reply.on_cancel(late);
        assert_eq!(late_runs.load(Ordering::SeqCst), 1);
        assert_eq!(early_runs.load(Ordering::SeqCst), 1);
        assert!(!reply.resolve(()), "nobody takes the answer");
    }

    #[tokio::test]
    async fn a_request_timeout_cancels_the_call() {
        let (reply, call) = Reply::<()>::channel();

        let timed_out = tokio::time::timeout(std::time::Duration::from_millis(1), call).await;

        assert!(timed_out.is_err());
        assert!(reply.is_cancelled());
    }

    #[tokio::test]
    async fn an_answered_call_is_not_cancelled() {
        let (reply, call) = Reply::channel();
        let (early_runs, early) = counter();
        reply.on_cancel(early);
        reply.resolve(());

        call.await.expect("an answer");

        let (late_runs, late) = counter();
        reply.on_cancel(late);
        assert!(!reply.is_cancelled());
        assert_eq!(early_runs.load(Ordering::SeqCst), 0);
        assert_eq!(late_runs.load(Ordering::SeqCst), 0);
        assert_eq!(Arc::strong_count(&early_runs), 1, "the callback is released");
    }

    #[test]
    fn a_callback_may_use_the_reply() {
        let (reply, call) = Reply::<()>::channel();
        let reply = Arc::new(reply);
        let (runs, count) = counter();
        let seen = Arc::clone(&reply);
        reply.on_cancel(move || {
            assert!(seen.is_cancelled());
            assert!(!seen.resolve(()));
            count();
        });

        drop(call);

        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }
}
