//! What every native binding shares: one runtime, one answer per host call, one view of a request and one
//! check of a response.
//!
//! The bindings of this repository use this module. It is not part of the public API and semantic versioning does
//! not cover it.
//!
//! No text of a host failure reaches the client, except the problem that the host raised on purpose.

// ~keep alef follows `pub mod` and re-exports and ignores `doc(hidden)` on a module, so each public item below
// carries its own `alef(skip)`.

mod deps;
mod failure;
mod hooks;
mod queue;
mod reply;
mod request;
mod response;

pub use deps::{CreateFn, DisposeFn, HostDependency, Scope, resolved};
pub use failure::HostFailure;
pub use hooks::{
    ErrorHookFn, HostError, HostResponseEdit, HostResponseView, RequestHookFn, ResponseHookFn, error_hook,
    request_hook, response_hook,
};
pub use queue::{QueueItem, Waiter, WorkQueue};
pub use reply::{HostCall, Reply};
pub use request::HostRequest;
pub use response::{HostBody, HostResponse};
pub use spikard_core::HostException;

use std::sync::{Mutex, MutexGuard, PoisonError};
use tokio::runtime::{Builder, Runtime};

/// Stack of a worker thread, the same as in the runtimes that alef generates. A deep future can overflow the
/// 2 MiB that Tokio gives a thread, and that aborts the host process.
const WORKER_STACK_SIZE: usize = 16 * 1024 * 1024;

static CURRENT: Mutex<Option<ProcessRuntime>> = Mutex::new(None);

/// A runtime and the process that has its worker threads.
struct ProcessRuntime {
    process: u32,
    runtime: &'static Runtime,
}

/// The multi-thread Tokio runtime of this process.
///
/// The first call creates it, unless [`set_runtime`] has named one. A forked child has none of the threads of its
/// parent, so it gets a runtime of its own.
///
/// # Errors
///
/// Returns the error of the operating system when the threads cannot be created.
#[cfg_attr(alef, alef(skip))]
pub fn runtime() -> Result<&'static Runtime, std::io::Error> {
    runtime_of(&CURRENT, std::process::id())
}

/// Make [`runtime`] return a runtime that the binding already has, so that the process has one set of workers.
///
/// The calling process must have created the runtime: a forked child has none of the threads of its parent, so
/// nothing would run there.
///
/// Returns `false` when this process already uses another runtime, which then stays in use, and when a parent
/// process registered this one before a fork. [`runtime`] then has the runtime to use.
#[must_use = "`false` means that the runtime was not adopted"]
#[cfg_attr(alef, alef(skip))]
pub fn set_runtime(runtime: &'static Runtime) -> bool {
    adopt(&CURRENT, std::process::id(), runtime)
}

fn runtime_of(current: &Mutex<Option<ProcessRuntime>>, process: u32) -> Result<&'static Runtime, std::io::Error> {
    // ~keep Held while the runtime is built, so that two first calls do not build two.
    let mut current = lock(current);
    if let Some(existing) = current.as_ref().filter(|existing| existing.process == process) {
        return Ok(existing.runtime);
    }
    let runtime = Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(WORKER_STACK_SIZE)
        .build()?;
    // ~keep Never dropped: the runtime of a forked parent has no threads here that a shutdown could wait for.
    let runtime: &'static Runtime = Box::leak(Box::new(runtime));
    *current = Some(ProcessRuntime { process, runtime });
    drop(current);
    Ok(runtime)
}

fn adopt(current: &Mutex<Option<ProcessRuntime>>, process: u32, runtime: &'static Runtime) -> bool {
    let mut current = lock(current);
    if let Some(existing) = current.as_ref() {
        let is_same_process = existing.process == process;
        let is_same_runtime = std::ptr::eq(existing.runtime, runtime);
        // ~keep The same runtime under another process id comes from before a fork, and its threads are not here.
        if is_same_process || is_same_runtime {
            return is_same_process && is_same_runtime;
        }
    }
    *current = Some(ProcessRuntime { process, runtime });
    drop(current);
    true
}

/// Lock a mutex. The data behind the locks of this module is valid after a panic, so poisoning is ignored.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARENT: u32 = 1;
    const CHILD: u32 = 2;

    #[test]
    fn a_process_has_one_runtime() {
        let first = runtime().expect("runtime");
        let second = runtime().expect("runtime");

        assert!(std::ptr::eq(first, second));
        assert!(set_runtime(first), "the runtime in use can be named again");
        assert_eq!(
            first.block_on(async { first.spawn(async { 7 }).await }).expect("task"),
            7
        );
    }

    #[test]
    fn a_forked_process_gets_its_own_runtime() {
        let current = Mutex::new(None);

        let parent = runtime_of(&current, PARENT).expect("runtime");
        let child = runtime_of(&current, CHILD).expect("runtime");

        assert!(!std::ptr::eq(parent, child));
        assert!(std::ptr::eq(child, runtime_of(&current, CHILD).expect("runtime")));
    }

    fn runtime_of_a_binding() -> &'static Runtime {
        let runtime = Builder::new_multi_thread().worker_threads(1).build().expect("runtime");
        Box::leak(Box::new(runtime))
    }

    #[test]
    fn a_forked_process_does_not_adopt_the_runtime_of_its_parent() {
        let current = Mutex::new(None);
        let inherited = runtime_of_a_binding();
        assert!(adopt(&current, PARENT, inherited));

        assert!(!adopt(&current, CHILD, inherited));

        let own = runtime_of(&current, CHILD).expect("runtime");
        assert!(!std::ptr::eq(own, inherited));
        assert_eq!(own.block_on(async { own.spawn(async { 7 }).await }).expect("task"), 7);
    }

    #[test]
    fn a_forked_process_adopts_a_runtime_that_it_created() {
        let current = Mutex::new(None);
        assert!(adopt(&current, PARENT, runtime_of_a_binding()));
        let created = runtime_of_a_binding();

        assert!(adopt(&current, CHILD, created));

        assert!(std::ptr::eq(created, runtime_of(&current, CHILD).expect("runtime")));
    }

    #[test]
    fn a_runtime_is_adopted_only_before_the_process_has_one() {
        let current = Mutex::new(None);
        let adopted = runtime_of_a_binding();

        assert!(adopt(&current, PARENT, adopted));
        let used = runtime_of(&current, PARENT).expect("runtime");
        assert!(std::ptr::eq(used, adopted));

        let own = runtime_of(&current, CHILD).expect("runtime");
        assert!(!adopt(&current, CHILD, adopted));
        assert!(std::ptr::eq(own, runtime_of(&current, CHILD).expect("runtime")));
    }
}
