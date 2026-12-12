//! `async` over tickets: a single-threaded executor driven by the host's own calls.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Wake, Waker};

use crate::replies::Reply;

type Task = Pin<Box<dyn Future<Output = ()>>>;

#[derive(Default)]
struct Executor {
    last_task: u64,
    tasks: HashMap<u64, Task>,
    ready: Arc<Ready>,
    /// Set while `run_ready` polls, so a task spawning a task doesn't poll from inside it.
    running: bool,
    /// The tickets a `Ticket` waits on, with its reply once it came.
    tickets: HashMap<u64, Waiting>,
}

#[derive(Default)]
struct Waiting {
    waker: Option<Waker>,
    reply: Option<Reply>,
}

/// The tasks woken since they last ran.
#[derive(Default)]
struct Ready(Mutex<VecDeque<u64>>);

impl Ready {
    fn push(&self, task: u64) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(task);
    }

    fn pop(&self) -> Option<u64> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
    }
}

struct TaskWaker {
    task: u64,
    ready: Arc<Ready>,
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.ready.push(self.task);
    }
}

thread_local! {
    static EXECUTOR: RefCell<Executor> = RefCell::default();
}

/// Runs `future` up to its first wait at once, and the rest as the replies it waits on come.
pub fn spawn(future: impl Future<Output = ()> + 'static) {
    EXECUTOR.with_borrow_mut(|executor| {
        executor.last_task += 1;
        let task = executor.last_task;
        executor.tasks.insert(task, Box::pin(future));
        executor.ready.push(task);
    });

    run_ready();
}

/// Hands `reply` to its waiting `Ticket` and runs what that wakes, or gives it back unclaimed.
pub(crate) fn resolve(ticket: u64, reply: Reply) -> Option<Reply> {
    let unclaimed = EXECUTOR.with_borrow_mut(|executor| {
        let Some(waiting) = executor.tickets.get_mut(&ticket) else {
            return Some(reply);
        };

        waiting.reply = Some(reply);
        if let Some(waker) = waiting.waker.take() {
            waker.wake();
        }

        None
    });

    run_ready();

    unclaimed
}

/// Polls every woken task until none is left.
fn run_ready() {
    let ready = EXECUTOR.with_borrow_mut(|executor| {
        if executor.running {
            return None;
        }
        executor.running = true;

        Some(Arc::clone(&executor.ready))
    });
    let Some(ready) = ready else {
        return;
    };

    while let Some(id) = ready.pop() {
        // Out of the map while it runs: its `Ticket`s borrow the executor.
        let Some(mut task) = EXECUTOR.with_borrow_mut(|executor| executor.tasks.remove(&id)) else {
            continue;
        };

        let waker = Waker::from(Arc::new(TaskWaker { task: id, ready: Arc::clone(&ready) }));
        if task
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
        {
            EXECUTOR.with_borrow_mut(|executor| executor.tasks.insert(id, task));
        }
    }

    EXECUTOR.with_borrow_mut(|executor| executor.running = false);
}

/// The reply to a host call that answered with a ticket, delivered through `on-reply`.
pub struct Ticket {
    id: u64,
}

impl Ticket {
    /// Waits for `id`'s reply from now on: `on-reply` hands it here, not to `Plugin::on_reply`.
    pub fn new(id: u64) -> Self {
        EXECUTOR.with_borrow_mut(|executor| executor.tickets.insert(id, Waiting::default()));

        Self { id }
    }
}

impl Future for Ticket {
    type Output = Reply;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Reply> {
        EXECUTOR.with_borrow_mut(|executor| {
            let Some(waiting) = executor.tickets.get_mut(&self.id) else {
                return Poll::Pending;
            };

            match waiting.reply.take() {
                Some(reply) => Poll::Ready(reply),
                None => {
                    waiting.waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
    }
}

/// A dropped ticket's late reply goes to `Plugin::on_reply` instead.
impl Drop for Ticket {
    fn drop(&mut self) {
        let _ = EXECUTOR.try_with(|executor| {
            if let Ok(mut executor) = executor.try_borrow_mut() {
                executor.tickets.remove(&self.id);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;

    fn written() -> Reply {
        Reply::Written(Ok(true))
    }

    #[test]
    fn a_reply_resumes_the_handler_awaiting_its_ticket() {
        let resumed = Rc::new(Cell::new(false));
        let seen = Rc::clone(&resumed);
        spawn(async move {
            let reply = Ticket::new(7).await;
            seen.set(matches!(reply, Reply::Written(Ok(true))));
        });
        assert!(!resumed.get());

        assert!(resolve(7, written()).is_none());
        assert!(resumed.get());
    }

    #[test]
    fn a_handler_runs_to_its_first_wait_at_once() {
        let steps = Rc::new(Cell::new(0));
        let counted = Rc::clone(&steps);
        spawn(async move {
            counted.set(1);
            Ticket::new(8).await;
            counted.set(2);
        });

        assert_eq!(steps.get(), 1);
        resolve(8, written());
        assert_eq!(steps.get(), 2);
    }

    #[test]
    fn a_reply_nobody_waits_for_is_given_back() {
        assert!(matches!(
            resolve(9, written()),
            Some(Reply::Written(Ok(true)))
        ));
    }

    #[test]
    fn two_handlers_resume_on_their_own_tickets() {
        let order = Rc::new(RefCell::new(Vec::new()));
        for ticket in [10, 11] {
            let order = Rc::clone(&order);
            spawn(async move {
                Ticket::new(ticket).await;
                order.borrow_mut().push(ticket);
            });
        }

        resolve(11, written());
        resolve(10, written());
        assert_eq!(*order.borrow(), [11, 10]);
    }

    #[test]
    fn a_handler_spawned_by_a_handler_runs_too() {
        let ran = Rc::new(Cell::new(false));
        let inner = Rc::clone(&ran);
        spawn(async move {
            Ticket::new(12).await;
            spawn(async move { inner.set(true) });
        });

        resolve(12, written());
        assert!(ran.get());
    }
}
