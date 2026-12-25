use super::{Reply, lock};
use std::collections::VecDeque;
use std::num::NonZeroUsize;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

/// What a [`WorkQueue`] holds
#[cfg_attr(alef, alef(skip))]
pub trait QueueItem: Send {
    /// Whether nobody waits for the result any more. [`WorkQueue::pop`] drops such an item.
    fn is_cancelled(&self) -> bool {
        false
    }
}

impl<T: Send + 'static> QueueItem for Reply<T> {
    fn is_cancelled(&self) -> bool {
        Self::is_cancelled(self)
    }
}

/// The work and the reply for its result
impl<W: Send, T: Send + 'static> QueueItem for (W, Reply<T>) {
    fn is_cancelled(&self) -> bool {
        self.1.is_cancelled()
    }
}

/// A bounded queue from async tasks to threads of the host
#[cfg_attr(alef, alef(skip))]
pub struct WorkQueue<T> {
    state: Mutex<State<T>>,
    /// One permit for each free place
    room: Semaphore,
}

struct State<T> {
    items: VecDeque<T>,
    /// Waiters whose thread found the queue empty, the longest wait first
    idle: VecDeque<Arc<Signal>>,
    closed: bool,
}

enum Next<T> {
    Item(T),
    Cancelled(T),
    Closed,
    Empty,
}

impl<T: QueueItem> WorkQueue<T> {
    /// Create a queue with room for `capacity` items.
    #[must_use]
    pub fn new(capacity: NonZeroUsize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                items: VecDeque::new(),
                idle: VecDeque::new(),
                closed: false,
            }),
            room: Semaphore::new(capacity.get().min(Semaphore::MAX_PERMITS)),
        })
    }

    /// Queue an item, waiting while the queue is full. The timeout of the request bounds the wait.
    ///
    /// # Errors
    ///
    /// Returns the item when the queue is closed.
    pub async fn push(&self, item: T) -> Result<(), T> {
        match self.room.acquire().await {
            // `take_next` gives the place back.
            Ok(permit) => permit.forget(),
            Err(_) => return Err(item),
        }
        let idle = {
            let mut state = lock(&self.state);
            if state.closed {
                return Err(item);
            }
            state.items.push_back(item);
            state.idle.pop_front()
        };
        if let Some(signal) = idle {
            signal.notify();
        }
        Ok(())
    }

    /// Take the oldest item, blocking the thread while there is none.
    ///
    /// Returns `None` when the queue is closed and empty, and when `waiter` is interrupted;
    /// [`is_closed`](Self::is_closed) tells which. An item whose reply is cancelled is dropped on this thread and
    /// not returned.
    pub fn pop(&self, waiter: &Waiter) -> Option<T> {
        self.pop_until(waiter, None)
    }

    /// Like [`pop`](Self::pop), but also return `None` when there is no item within `timeout`.
    pub fn pop_timeout(&self, waiter: &Waiter, timeout: Duration) -> Option<T> {
        // ~keep A timeout that ends after the last `Instant` is no limit.
        self.pop_until(waiter, Instant::now().checked_add(timeout))
    }

    /// Refuse new items and wake every thread that waits. Items already queued can still be taken.
    pub fn close(&self) {
        let idle = {
            let mut state = lock(&self.state);
            state.closed = true;
            std::mem::take(&mut state.idle)
        };
        self.room.close();
        for signal in idle {
            signal.notify();
        }
    }

    /// Whether [`close`](Self::close) was called
    #[must_use]
    pub fn is_closed(&self) -> bool {
        lock(&self.state).closed
    }

    fn pop_until(&self, waiter: &Waiter, deadline: Option<Instant>) -> Option<T> {
        let signal = &waiter.0;
        if signal.take_interrupt() {
            return None;
        }
        loop {
            match self.take_next(signal) {
                Next::Item(item) => return Some(item),
                Next::Cancelled(item) => drop(item),
                Next::Closed => return None,
                Next::Empty => match signal.wait(deadline) {
                    Wake::Notified => {}
                    Wake::Interrupted | Wake::TimedOut => {
                        self.stop_waiting(signal);
                        return None;
                    }
                },
            }
        }
    }

    /// Take the oldest item, or note that the thread of `signal` waits for one.
    fn take_next(&self, signal: &Arc<Signal>) -> Next<T> {
        let item = {
            let mut state = lock(&self.state);
            state.forget(signal);
            match state.items.pop_front() {
                Some(item) => item,
                None if state.closed => return Next::Closed,
                None => {
                    state.idle.push_back(Arc::clone(signal));
                    return Next::Empty;
                }
            }
        };
        self.room.add_permits(1);
        if item.is_cancelled() {
            Next::Cancelled(item)
        } else {
            Next::Item(item)
        }
    }

    /// Note that the thread of `signal` no longer waits.
    fn stop_waiting(&self, signal: &Arc<Signal>) {
        let successor = {
            let mut state = lock(&self.state);
            state.forget(signal);
            // ~keep `push` may have woken this thread for an item that it now leaves behind.
            if state.items.is_empty() {
                None
            } else {
                state.idle.pop_front()
            }
        };
        if let Some(successor) = successor {
            successor.notify();
        }
    }
}

impl<T> State<T> {
    fn forget(&mut self, signal: &Arc<Signal>) {
        self.idle.retain(|idle| !Arc::ptr_eq(idle, signal));
    }
}

/// The place where one thread of the host waits in [`WorkQueue::pop`]
///
/// One thread at a time pops with a waiter. Any thread may interrupt it, which is what the unblock function of
/// Ruby needs.
#[derive(Default)]
#[cfg_attr(alef, alef(skip))]
pub struct Waiter(Arc<Signal>);

impl Waiter {
    /// Create a waiter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// End the wait of this waiter, and of no other.
    ///
    /// Without a wait to end, the next `pop` with this waiter returns `None` at once, so an interrupt that comes
    /// just before the wait is not lost. That `pop` leaves the queued items alone.
    pub fn interrupt(&self) {
        self.0.interrupt();
    }
}

#[derive(Default)]
struct Signal {
    flags: Mutex<Flags>,
    changed: Condvar,
}

#[derive(Default)]
struct Flags {
    notified: bool,
    interrupted: bool,
}

enum Wake {
    Notified,
    Interrupted,
    TimedOut,
}

impl Signal {
    fn notify(&self) {
        lock(&self.flags).notified = true;
        self.changed.notify_one();
    }

    fn interrupt(&self) {
        lock(&self.flags).interrupted = true;
        self.changed.notify_one();
    }

    fn take_interrupt(&self) -> bool {
        std::mem::take(&mut lock(&self.flags).interrupted)
    }

    fn wait(&self, deadline: Option<Instant>) -> Wake {
        let mut flags = lock(&self.flags);
        loop {
            if std::mem::take(&mut flags.interrupted) {
                return Wake::Interrupted;
            }
            if std::mem::take(&mut flags.notified) {
                return Wake::Notified;
            }
            flags = if let Some(deadline) = deadline {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Wake::TimedOut;
                }
                self.changed
                    .wait_timeout(flags, remaining)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            } else {
                self.changed.wait(flags).unwrap_or_else(PoisonError::into_inner)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::HostCall;
    use std::thread;

    /// Longest time that a test waits for something that must happen.
    const LIMIT: Duration = Duration::from_secs(10);
    /// Time that a test gives to something that must not happen.
    const GRACE: Duration = Duration::from_millis(50);

    impl QueueItem for u32 {}

    fn queue(capacity: usize) -> Arc<WorkQueue<u32>> {
        WorkQueue::new(NonZeroUsize::new(capacity).expect("a capacity"))
    }

    /// Wait until `count` threads wait for an item.
    fn wait_for_idle<T>(queue: &WorkQueue<T>, count: usize) {
        let start = Instant::now();
        while lock(&queue.state).idle.len() != count {
            assert!(start.elapsed() < LIMIT, "{count} threads do not wait");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[tokio::test]
    async fn items_are_taken_in_order() {
        let queue = queue(2);
        let waiter = Waiter::new();
        queue.push(1).await.expect("an open queue");
        queue.push(2).await.expect("an open queue");

        assert_eq!(queue.pop(&waiter), Some(1));
        assert_eq!(queue.pop(&waiter), Some(2));
        assert_eq!(queue.pop_timeout(&waiter, Duration::ZERO), None);
        assert!(!queue.is_closed());
    }

    #[tokio::test]
    async fn a_full_queue_blocks_until_an_item_is_taken() {
        let queue = queue(1);
        queue.push(1).await.expect("an open queue");
        assert!(tokio::time::timeout(GRACE, queue.push(2)).await.is_err());

        assert_eq!(queue.pop(&Waiter::new()), Some(1));

        let pushed = tokio::time::timeout(LIMIT, queue.push(3))
            .await
            .expect("room for an item");
        assert_eq!(pushed, Ok(()));
        assert_eq!(
            queue.pop(&Waiter::new()),
            Some(3),
            "the push that timed out left nothing"
        );
    }

    #[tokio::test]
    async fn closing_ends_a_blocked_push() {
        let queue = queue(1);
        queue.push(1).await.expect("an open queue");
        let blocked = tokio::spawn({
            let queue = Arc::clone(&queue);
            async move { queue.push(2).await }
        });
        tokio::task::yield_now().await;
        assert!(!blocked.is_finished());

        queue.close();

        assert_eq!(blocked.await.expect("task"), Err(2));
        assert_eq!(queue.push(3).await, Err(3));
        assert!(queue.is_closed());
        assert_eq!(queue.pop(&Waiter::new()), Some(1), "a queued item can still be taken");
        assert_eq!(queue.pop(&Waiter::new()), None);
    }

    #[test]
    fn closing_wakes_every_thread() {
        let queue = queue(1);
        let threads: Vec<_> = (0..3)
            .map(|_| {
                let queue = Arc::clone(&queue);
                thread::spawn(move || queue.pop(&Waiter::new()))
            })
            .collect();
        wait_for_idle(&queue, 3);

        queue.close();

        for thread in threads {
            assert_eq!(thread.join().expect("thread"), None);
        }
    }

    #[tokio::test]
    async fn an_interrupt_wakes_only_its_waiter() {
        let queue = queue(1);
        let interrupted = Arc::new(Waiter::new());
        let first = thread::spawn({
            let (queue, waiter) = (Arc::clone(&queue), Arc::clone(&interrupted));
            move || queue.pop(&waiter)
        });
        let second = thread::spawn({
            let queue = Arc::clone(&queue);
            move || queue.pop(&Waiter::new())
        });
        wait_for_idle(&queue, 2);

        interrupted.interrupt();

        assert_eq!(first.join().expect("thread"), None);
        wait_for_idle(&queue, 1);
        queue.push(7).await.expect("an open queue");
        assert_eq!(second.join().expect("thread"), Some(7));
    }

    #[tokio::test]
    async fn an_interrupt_before_the_wait_is_kept_for_one_pop() {
        let queue = queue(1);
        let waiter = Waiter::new();
        queue.push(1).await.expect("an open queue");

        waiter.interrupt();

        assert_eq!(queue.pop(&waiter), None);
        assert_eq!(queue.pop(&waiter), Some(1));
    }

    #[test]
    fn a_thread_that_stops_waiting_passes_its_wake_on() {
        let queue = queue(1);
        let leaving = Arc::new(Signal::default());
        assert!(matches!(queue.take_next(&leaving), Next::Empty));
        let waiting = thread::spawn({
            let queue = Arc::clone(&queue);
            move || queue.pop_timeout(&Waiter::new(), LIMIT)
        });
        wait_for_idle(&queue, 2);
        // The state after a push that chose `leaving` just as it was interrupted.
        {
            let mut state = lock(&queue.state);
            state.items.push_back(7);
            state.idle.pop_front();
        }

        queue.stop_waiting(&leaving);

        assert_eq!(waiting.join().expect("thread"), Some(7));
    }

    #[test]
    fn a_timeout_ends_the_wait() {
        let queue = queue(1);
        let start = Instant::now();

        assert_eq!(queue.pop_timeout(&Waiter::new(), GRACE), None);

        assert!(start.elapsed() >= GRACE);
        wait_for_idle(&queue, 0);
    }

    #[tokio::test]
    async fn a_cancelled_item_is_skipped_and_frees_its_place() {
        let queue: Arc<WorkQueue<(u32, Reply<()>)>> = WorkQueue::new(NonZeroUsize::MIN);
        let waiter = Waiter::new();
        let (reply, call): (_, HostCall<()>) = Reply::channel();
        assert!(queue.push((1, reply)).await.is_ok());
        drop(call);

        assert!(queue.pop_timeout(&waiter, Duration::ZERO).is_none());

        let (reply, _call) = Reply::channel();
        let pushed = tokio::time::timeout(LIMIT, queue.push((2, reply))).await;
        assert!(pushed.expect("room for an item").is_ok());
        let (work, reply) = queue.pop(&waiter).expect("the item that is not cancelled");
        assert_eq!(work, 2);
        assert!(reply.resolve(()));
    }

    #[test]
    fn every_item_reaches_one_of_many_threads() {
        const THREADS: usize = 4;
        const ITEMS: u32 = 1_000;
        let queue = queue(8);
        let threads: Vec<_> = (0..THREADS)
            .map(|_| {
                let queue = Arc::clone(&queue);
                thread::spawn(move || {
                    let waiter = Waiter::new();
                    let mut taken = Vec::new();
                    while let Some(item) = queue.pop(&waiter) {
                        taken.push(item);
                    }
                    taken
                })
            })
            .collect();

        crate::host::runtime().expect("runtime").block_on(async {
            for item in 0..ITEMS {
                queue.push(item).await.expect("an open queue");
            }
        });
        queue.close();

        let mut taken: Vec<_> = threads
            .into_iter()
            .flat_map(|thread| thread.join().expect("thread"))
            .collect();
        taken.sort_unstable();
        assert_eq!(taken, (0..ITEMS).collect::<Vec<_>>());
    }
}
