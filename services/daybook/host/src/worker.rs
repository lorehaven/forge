//! One thread does the talking to the services, one call after another.
//!
//! So two quick changes reach the service in the order they were made. The answer comes back as a message for the
//! program's own thread to give to the waiting callback.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use daybook_net::NetError;

use crate::remote::{Op, Remote, Reply};

/// What the worker thread sends back: the request's number and its answer, to be given to [`Worker::complete`].
pub type Answer = Box<dyn Any + Send>;

type Callback = Box<dyn FnOnce(Answer)>;
type Watcher = Rc<dyn Fn(Answer)>;
type Sink = Arc<Mutex<Box<dyn Fn(u64, Answer) + Send>>>;

/// What a thread of its own sends back: something on the way, or the end.
enum Step {
    Progress(Answer),
    Done(Answer),
}
type Job = (u64, Box<dyn FnOnce() -> Answer + Send>);

pub struct Worker {
    jobs: Sender<Job>,
    waiting: RefCell<HashMap<u64, Callback>>,
    watching: RefCell<HashMap<u64, Watcher>>,
    answers: Sink,
    next: Cell<u64>,
}

impl std::fmt::Debug for Worker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Worker")
            .field("next", &self.next)
            .finish_non_exhaustive()
    }
}

impl Worker {
    /// `answers` is called on the worker thread with each result; it must get it to the program's thread and there to
    /// [`complete`](Self::complete).
    #[must_use]
    pub fn new(answers: impl Fn(u64, Answer) + Send + 'static) -> Rc<Self> {
        let (jobs, queue) = channel::<Job>();
        let answers: Sink = Arc::new(Mutex::new(Box::new(answers)));
        let send = Arc::clone(&answers);
        std::thread::spawn(move || {
            for (id, work) in queue {
                let answer = work();
                (send.lock().unwrap_or_else(PoisonError::into_inner))(id, answer);
            }
        });
        Rc::new(Self {
            jobs,
            waiting: RefCell::default(),
            watching: RefCell::default(),
            answers,
            next: Cell::new(0),
        })
    }

    /// Runs one operation and gives its result to `then` on the program's thread.
    pub fn call(
        &self,
        remote: &Arc<Remote>,
        op: Op,
        then: impl FnOnce(Result<Reply, NetError>) + 'static,
    ) {
        let remote = Arc::clone(remote);
        self.enqueue(move || remote.execute(op), then);
    }

    /// Signs in with the phone on a thread of its own: `shown` gets the number to type in the phone app and the link of the phone app, `then` how it ended.
    pub fn phone_sign_in(
        &self,
        remote: &Arc<Remote>,
        server: &str,
        shown: impl Fn(String, String) + 'static,
        then: impl FnOnce(Result<Reply, NetError>) + 'static,
    ) {
        let (remote, server) = (Arc::clone(remote), server.to_string());
        self.detached(
            move |tell: &dyn Fn((String, String))| {
                remote
                    .phone_sign_in(&server, |number, link| {
                        tell((number.to_string(), link.to_string()));
                    })
                    .map(|user| user.map_or(Reply::Done, Reply::User))
            },
            move |(number, link)| shown(number, link),
            then,
        );
    }

    /// Runs `work` in its turn and gives its result to `then` on the program's thread.
    pub fn enqueue<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(T) + 'static,
    ) {
        self.next.set(self.next.get() + 1);
        let id = self.next.get();
        self.waiting.borrow_mut().insert(
            id,
            Box::new(move |answer: Answer| {
                if let Ok(result) = answer.downcast::<T>() {
                    then(*result);
                }
            }),
        );
        let _ = self.jobs.send((id, Box::new(move || Box::new(work()))));
    }

    /// Runs `work` on a thread of its own (it may wait a long time, and must not hold up the calls that queue behind
    /// each other): `work` is given a function that tells `progress` something on the way, and its result goes to `then`;
    /// both run on the program's thread.
    pub fn detached<P: Send + 'static, T: Send + 'static>(
        &self,
        work: impl FnOnce(&dyn Fn(P)) -> T + Send + 'static,
        progress: impl Fn(P) + 'static,
        then: impl FnOnce(T) + 'static,
    ) {
        self.next.set(self.next.get() + 1);
        let id = self.next.get();
        self.waiting.borrow_mut().insert(
            id,
            Box::new(move |answer: Answer| {
                if let Ok(result) = answer.downcast::<T>() {
                    then(*result);
                }
            }),
        );
        self.watching.borrow_mut().insert(
            id,
            Rc::new(move |answer: Answer| {
                if let Ok(step) = answer.downcast::<P>() {
                    progress(*step);
                }
            }),
        );
        let answers = Arc::clone(&self.answers);
        std::thread::spawn(move || {
            let tell = |step: Step| {
                (answers.lock().unwrap_or_else(PoisonError::into_inner))(id, Box::new(step));
            };
            let result = work(&|p: P| tell(Step::Progress(Box::new(p))));
            tell(Step::Done(Box::new(result)));
        });
    }

    /// The worker's answer to request `id`.
    pub fn complete(&self, id: u64, answer: Answer) {
        let answer = match answer.downcast::<Step>() {
            Ok(step) => match *step {
                Step::Progress(p) => {
                    let watcher = self.watching.borrow().get(&id).cloned();
                    if let Some(watcher) = watcher {
                        watcher(p);
                    }
                    return;
                }
                Step::Done(done) => {
                    self.watching.borrow_mut().remove(&id);
                    done
                }
            },
            Err(plain) => plain,
        };
        let then = self.waiting.borrow_mut().remove(&id);
        if let Some(then) = then {
            then(answer);
        }
    }
}
