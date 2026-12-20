//! Background evaluation, so slow ops never stall the UI.
//!
//! The UI sends a [`Job`] whenever the document changes. The worker thread coalesces queued
//! jobs to the newest, evaluates it with a persistent [`Evaluator`] (so unchanged steps come
//! from cache), and sends back an [`Outcome`]. Outcomes of superseded jobs are dropped.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use seamsmith_core::metrics::{SeamScore, seam_score};
use seamsmith_core::stochastic::{self, Prepared};
use seamsmith_core::{Evaluator, Graph, Image, NodeId, Source};

/// One evaluation request.
pub struct Job {
    /// Increases with every job; outcomes carry it back.
    pub generation: u64,
    /// Snapshot of the graph to evaluate.
    pub graph: Graph,
    /// The node whose image to compute.
    pub node: NodeId,
    /// The loaded sources.
    pub sources: Vec<Source>,
    /// Also prepare the stochastic textures of the result.
    pub stochastic: bool,
}

/// The result of one [`Job`].
pub struct Outcome {
    /// The job's generation.
    pub generation: u64,
    /// The image, or why there is none.
    pub image: Result<Arc<Image>, String>,
    /// Seam score of the image.
    pub score: Option<SeamScore>,
    /// Stochastic textures, when the job asked for them.
    pub prepared: Option<Arc<Prepared>>,
    /// Wall time the job took.
    pub elapsed: Duration,
}

/// Handle on the worker thread.
pub struct Worker {
    /// Jobs to the thread.
    jobs: Sender<Job>,
    /// Outcomes from the thread.
    outcomes: Receiver<Outcome>,
    /// Generation of the newest job sent; `0` before the first.
    latest: u64,
    /// Whether the newest job's outcome is still outstanding.
    busy: bool,
}

impl Worker {
    /// Start the worker thread.
    ///
    /// # Panics
    ///
    /// Panics if the OS refuses to spawn a thread.
    pub fn spawn() -> Self {
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let (outcome_tx, outcomes) = mpsc::channel();
        std::thread::Builder::new()
            .name("seamsmith-eval".into())
            .spawn(move || run(&job_rx, &outcome_tx))
            .expect("spawning the evaluation thread");

        Self {
            jobs,
            outcomes,
            latest: 0,
            busy: false,
        }
    }

    /// Queue an evaluation; supersedes any job still pending.
    pub fn submit(&mut self, mut job: Job) {
        self.latest += 1;
        job.generation = self.latest;
        self.busy = true;
        // A dead worker shows up as `busy` forever; nothing else to do here.
        let _ = self.jobs.send(job);
    }

    /// The outcome of the newest job, once it is done.
    pub fn poll(&mut self) -> Option<Outcome> {
        let newest = self
            .outcomes
            .try_iter()
            .filter(|o| o.generation == self.latest)
            .last();
        if newest.is_some() {
            self.busy = false;
        }

        newest
    }

    /// Whether the newest job is still running.
    pub fn is_busy(&self) -> bool {
        self.busy
    }
}

/// The worker thread's loop: evaluate the newest queued job until the UI hangs up.
fn run(jobs: &Receiver<Job>, outcomes: &Sender<Outcome>) {
    let mut evaluator = Evaluator::default();
    let mut stochastic_cache: Option<(Arc<Image>, Arc<Prepared>)> = None;

    while let Ok(first) = jobs.recv() {
        let job = jobs.try_iter().last().unwrap_or(first);
        let outcome = evaluate(&mut evaluator, &mut stochastic_cache, &job);
        if outcomes.send(outcome).is_err() {
            return;
        }
    }
}

/// Run one job, turning op panics into errors so one bad op does not kill the worker.
fn evaluate(
    evaluator: &mut Evaluator,
    cache: &mut Option<(Arc<Image>, Arc<Prepared>)>,
    job: &Job,
) -> Outcome {
    let started = Instant::now();
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
        evaluator
            .eval(&job.graph, job.node, &job.sources)
            .map_err(|e| e.to_string())
    }))
    .unwrap_or_else(|_| {
        *evaluator = Evaluator::default();
        Err("an op panicked; see the terminal".into())
    });

    let score = result.as_ref().ok().map(|img| seam_score(img));
    let prepared = match (&result, job.stochastic) {
        (Ok(img), true) => Some(prepare_cached(cache, img)),
        _ => None,
    };

    Outcome {
        generation: job.generation,
        image: result,
        score,
        prepared,
        elapsed: started.elapsed(),
    }
}

/// Stochastic textures of `img`, reusing the last ones if the image is the same.
fn prepare_cached(
    cache: &mut Option<(Arc<Image>, Arc<Prepared>)>,
    img: &Arc<Image>,
) -> Arc<Prepared> {
    if let Some((cached, prepared)) = cache.as_ref()
        && Arc::ptr_eq(cached, img)
    {
        return Arc::clone(prepared);
    }

    let prepared = Arc::new(stochastic::prepare(img));
    *cache = Some((Arc::clone(img), Arc::clone(&prepared)));
    prepared
}
