//! The threading engine. This file is the core of the project.
//!
//! The job in three steps:
//!   1. SPLIT   cut the list into `k` contiguous parts (`split_evenly`)
//!   2. WORK    start one OS thread per part. Each thread summarises its own
//!              part into a `Tally` (sum, even count, ...) (`worker`)
//!   3. MERGE   wait for every thread (join) and add the tallies together
//!              (`run_parallel`)
//!
//! Nothing here knows about the GUI. The window only reads the `Progress`
//! counters and receives `WorkerEvent`s through a callback.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

use crate::os;

/// How many numbers a worker handles between two progress updates.
const BLOCK: usize = 32 * 1024;

/// In slow-motion mode each worker takes about this long, so people can watch it.
const SLOW_MOTION_TOTAL: Duration = Duration::from_secs(4);
const SLOW_MOTION_STEPS: usize = 120;

// ───────────────────────────── 1. Splitting ─────────────────────────────

/// One slice of the input list: indices `start..end` (end not included).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub index: usize,
    pub start: usize,
    pub end: usize,
}

impl Part {
    pub fn len(&self) -> usize {
        self.end - self.start
    }
}

/// Cut `len` items into `k` back-to-back parts whose sizes differ by at most one.
///
/// Example: 10 items into 3 parts gives sizes 4, 3, 3
/// (`10 / 3 = 3` for everyone, plus 1 extra for the first `10 % 3 = 1` part).
pub fn split_evenly(len: usize, k: usize) -> Vec<Part> {
    let k = k.max(1);
    let base = len / k;
    let extra = len % k;

    let mut parts = Vec::with_capacity(k);
    let mut start = 0;
    for index in 0..k {
        let size = if index < extra { base + 1 } else { base };
        parts.push(Part { index, start, end: start + size });
        start += size;
    }
    parts
}

// ───────────────────────────── 2. What a thread computes ─────────────────────────────

/// The summary of some numbers. Two tallies can be merged into one, which is
/// exactly what makes the work easy to split between threads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tally {
    pub count: u64,
    pub sum: i128,
    pub evens: u64,
    pub min: i64,
    pub max: i64,
    /// Only filled in when the "count primes" option is on.
    pub primes: u64,
}

impl Tally {
    pub const EMPTY: Tally = Tally { count: 0, sum: 0, evens: 0, min: i64::MAX, max: i64::MIN, primes: 0 };

    pub fn odds(&self) -> u64 {
        self.count - self.evens
    }

    fn add(&mut self, x: i64, prime: bool) {
        self.count += 1;
        self.sum += x as i128;
        self.evens += u64::from(x % 2 == 0);
        self.min = self.min.min(x);
        self.max = self.max.max(x);
        self.primes += u64::from(prime);
    }

    pub fn merge(self, other: Tally) -> Tally {
        Tally {
            count: self.count + other.count,
            sum: self.sum + other.sum,
            evens: self.evens + other.evens,
            min: self.min.min(other.min),
            max: self.max.max(other.max),
            primes: self.primes + other.primes,
        }
    }

    /// Single-threaded reference answer.
    pub fn of(numbers: &[i64], count_primes: bool) -> Tally {
        let mut t = Tally::EMPTY;
        for &x in numbers {
            t.add(x, count_primes && is_prime(x));
        }
        t
    }
}

/// Trial division by 2, 3 and then 6k-1 / 6k+1. Deliberately CPU-heavy:
/// it turns "summing numbers" into work where extra cores really help.
pub fn is_prime(n: i64) -> bool {
    if n < 2 {
        return false;
    }
    if n < 4 {
        return true;
    }
    if n % 2 == 0 || n % 3 == 0 {
        return false;
    }
    let mut d = 5;
    while d * d <= n {
        if n % d == 0 || n % (d + 2) == 0 {
            return false;
        }
        d += 6;
    }
    true
}

// ───────────────────────────── Where results go ─────────────────────────────

/// Where the workers put their results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    /// Each thread fills its own private tally; the main thread merges them after
    /// `join`. No sharing while working, so no locks are needed.
    PrivateTallies,
    /// All threads update ONE tally protected by a mutex (lock per number).
    SharedMutex,
    /// All threads update ONE tally made of atomic counters.
    SharedAtomics,
}

impl Strategy {
    #[cfg(test)]
    pub const ALL: [Strategy; 3] = [Strategy::PrivateTallies, Strategy::SharedMutex, Strategy::SharedAtomics];

    pub fn label(self) -> &'static str {
        match self {
            Strategy::PrivateTallies => "each thread keeps its own result",
            Strategy::SharedMutex => "one shared result with a mutex lock",
            Strategy::SharedAtomics => "one shared result with atomic counters",
        }
    }
}

/// A tally that many threads can update at once without a lock.
struct AtomicTally {
    count: AtomicU64,
    sum: AtomicI64,
    evens: AtomicU64,
    min: AtomicI64,
    max: AtomicI64,
    primes: AtomicU64,
}

impl AtomicTally {
    fn new() -> Self {
        AtomicTally {
            count: AtomicU64::new(0),
            sum: AtomicI64::new(0),
            evens: AtomicU64::new(0),
            min: AtomicI64::new(i64::MAX),
            max: AtomicI64::new(i64::MIN),
            primes: AtomicU64::new(0),
        }
    }

    fn add(&self, x: i64, prime: bool) {
        self.count.fetch_add(1, Relaxed);
        self.sum.fetch_add(x, Relaxed);
        if x % 2 == 0 {
            self.evens.fetch_add(1, Relaxed);
        }
        self.min.fetch_min(x, Relaxed);
        self.max.fetch_max(x, Relaxed);
        if prime {
            self.primes.fetch_add(1, Relaxed);
        }
    }

    fn snapshot(&self) -> Tally {
        Tally {
            count: self.count.load(Relaxed),
            sum: self.sum.load(Relaxed) as i128,
            evens: self.evens.load(Relaxed),
            min: self.min.load(Relaxed),
            max: self.max.load(Relaxed),
            primes: self.primes.load(Relaxed),
        }
    }
}

// ───────────────────────────── Talking to the window ─────────────────────────────

/// Shared counters the window reads every frame to draw the progress bars.
pub struct Progress {
    /// `done[i]` = how many numbers worker `i` has finished.
    pub done: Vec<AtomicUsize>,
    /// Set by the Stop button; workers check it between blocks.
    pub stop: AtomicBool,
}

impl Progress {
    pub fn new(workers: usize) -> Self {
        Progress { done: (0..workers).map(|_| AtomicUsize::new(0)).collect(), stop: AtomicBool::new(false) }
    }
}

/// Sent the moment a worker starts or ends, so the window can log it live.
#[derive(Clone, Debug)]
pub enum WorkerEvent {
    Started { part: Part, name: String, tid: u64, cpu: Option<u32>, at: Duration },
    Finished { part: Part, name: String, cpus: Vec<u32>, at: Duration },
}

#[derive(Clone, Copy, Debug)]
pub struct RunConfig {
    pub threads: usize,
    pub strategy: Strategy,
    pub count_primes: bool,
    pub slow_motion: bool,
}

/// What one worker thread reports back when it is joined.
#[derive(Clone, Debug)]
pub struct WorkerReport {
    pub part: Part,
    pub name: String,
    pub tid: u64,
    /// CPUs the thread was seen on, in order. More than one = the OS moved it.
    pub cpus: Vec<u32>,
    /// Time from the start of the run until the coordinator asked the OS for this thread...
    pub spawned_at: Duration,
    /// ...until the thread's first instruction ran...
    pub started_at: Duration,
    /// ...and until it returned.
    pub finished_at: Duration,
    /// The private tally. `None` for the shared strategies: there is nothing private.
    pub tally: Option<Tally>,
    pub processed: usize,
}

pub struct ParallelRun {
    pub workers: Vec<WorkerReport>,
    pub total: Tally,
    /// Spawn + work + join, measured by the coordinator.
    pub wall: Duration,
    pub stopped: bool,
}

// ───────────────────────────── 3. Running it ─────────────────────────────

/// Everything one worker needs. It only *borrows* its slice of the list:
/// threads of one process share memory, so nothing is copied.
struct WorkerInput<'a> {
    part: Part,
    numbers: &'a [i64],
    config: RunConfig,
    clock: Instant,
    spawned_at: Duration,
    progress: &'a Progress,
    shared_mutex: &'a Mutex<Tally>,
    shared_atomics: &'a AtomicTally,
    notify: &'a (dyn Fn(WorkerEvent) + Sync),
}

/// Split `numbers`, run one thread per part, wait for all of them, merge.
pub fn run_parallel(
    numbers: &[i64],
    config: RunConfig,
    progress: &Progress,
    notify: &(dyn Fn(WorkerEvent) + Sync),
) -> ParallelRun {
    let parts = split_evenly(numbers.len(), config.threads);
    let shared_mutex = Mutex::new(Tally::EMPTY);
    let shared_atomics = AtomicTally::new();
    let clock = Instant::now();

    // `thread::scope` guarantees every thread is joined before it returns,
    // which is what allows the threads to borrow `numbers` safely.
    let workers: Vec<WorkerReport> = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(parts.len());
        for &part in &parts {
            let input = WorkerInput {
                part,
                numbers: &numbers[part.start..part.end],
                config,
                clock,
                spawned_at: clock.elapsed(),
                progress,
                shared_mutex: &shared_mutex,
                shared_atomics: &shared_atomics,
                notify,
            };
            // Ask the OS for a new thread with a readable name.
            let handle = thread::Builder::new()
                .name(format!("worker-{}", part.index))
                .spawn_scoped(scope, move || worker(input))
                .expect("the OS refused to create a thread");
            handles.push(handle);
        }

        // join(): block until each thread finishes and take its report.
        handles.into_iter().map(|h| h.join().expect("a worker thread panicked")).collect()
    });
    let wall = clock.elapsed();

    let total = match config.strategy {
        Strategy::PrivateTallies => workers.iter().filter_map(|w| w.tally).fold(Tally::EMPTY, Tally::merge),
        Strategy::SharedMutex => *shared_mutex.lock().unwrap(),
        Strategy::SharedAtomics => shared_atomics.snapshot(),
    };
    let stopped = progress.stop.load(Relaxed);
    ParallelRun { workers, total, wall, stopped }
}

/// The code every worker thread runs.
fn worker(input: WorkerInput) -> WorkerReport {
    let started_at = input.clock.elapsed();
    let name = thread::current().name().unwrap_or("worker").to_string();
    let tid = os::thread_id();
    let mut cpus = Vec::new();
    remember_cpu(&mut cpus);

    (input.notify)(WorkerEvent::Started { part: input.part, name: name.clone(), tid, cpu: cpus.first().copied(), at: started_at });

    let (block, pause) = if input.config.slow_motion {
        ((input.numbers.len() / SLOW_MOTION_STEPS).max(1), Some(SLOW_MOTION_TOTAL / SLOW_MOTION_STEPS as u32))
    } else {
        (BLOCK, None)
    };

    let primes = input.config.count_primes;
    let mut mine = Tally::EMPTY;
    let mut processed = 0;

    for chunk in input.numbers.chunks(block) {
        if input.progress.stop.load(Relaxed) {
            break;
        }
        match input.config.strategy {
            Strategy::PrivateTallies => {
                for &x in chunk {
                    mine.add(x, primes && is_prime(x));
                }
            }
            Strategy::SharedMutex => {
                for &x in chunk {
                    let prime = primes && is_prime(x); // heavy part stays outside the lock
                    input.shared_mutex.lock().unwrap().add(x, prime);
                }
            }
            Strategy::SharedAtomics => {
                for &x in chunk {
                    input.shared_atomics.add(x, primes && is_prime(x));
                }
            }
        }
        processed += chunk.len();
        input.progress.done[input.part.index].store(processed, Relaxed);
        remember_cpu(&mut cpus);
        if let Some(pause) = pause {
            thread::sleep(pause);
        }
    }

    let finished_at = input.clock.elapsed();
    (input.notify)(WorkerEvent::Finished { part: input.part, name: name.clone(), cpus: cpus.clone(), at: finished_at });

    WorkerReport {
        part: input.part,
        name,
        tid,
        cpus,
        spawned_at: input.spawned_at,
        started_at,
        finished_at,
        tally: (input.config.strategy == Strategy::PrivateTallies).then_some(mine),
        processed,
    }
}

/// Record the current CPU if it differs from the last one we saw.
fn remember_cpu(cpus: &mut Vec<u32>) {
    if let Some(cpu) = os::current_cpu() {
        if cpus.last() != Some(&cpu) && cpus.len() < 64 {
            cpus.push(cpu);
        }
    }
}

/// The same work on the calling thread only. Used as the reference answer and
/// as the baseline for the speedup.
pub fn run_sequential(numbers: &[i64], count_primes: bool) -> (Tally, Duration) {
    let clock = Instant::now();
    let tally = Tally::of(numbers, count_primes);
    (tally, clock.elapsed())
}

// ───────────────────────────── Benchmark ─────────────────────────────

#[derive(Clone, Copy, Debug)]
pub struct BenchPoint {
    pub threads: usize,
    /// Median of several runs, so one unlucky run does not distort the chart.
    pub median: Duration,
}

pub const BENCH_THREADS: [usize; 10] = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32];
const BENCH_REPEATS: usize = 5;

pub fn median_sequential(numbers: &[i64], count_primes: bool) -> Duration {
    median((0..BENCH_REPEATS).map(|_| run_sequential(numbers, count_primes).1).collect())
}

/// Time `run_parallel` for one thread count (private tallies, full speed).
pub fn bench_point(numbers: &[i64], threads: usize, count_primes: bool) -> BenchPoint {
    let config = RunConfig { threads, strategy: Strategy::PrivateTallies, count_primes, slow_motion: false };
    let times = (0..BENCH_REPEATS)
        .map(|_| run_parallel(numbers, config, &Progress::new(threads), &|_| {}).wall)
        .collect();
    BenchPoint { threads, median: median(times) }
}

fn median(mut times: Vec<Duration>) -> Duration {
    times.sort();
    times[times.len() / 2]
}

// ───────────────────────────── Tests ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_cover_the_list_exactly_once() {
        for len in [0, 1, 2, 7, 10, 1000, 1001] {
            for k in 1..=13 {
                let parts = split_evenly(len, k);
                assert_eq!(parts.len(), k);
                assert_eq!(parts[0].start, 0);
                assert_eq!(parts.last().unwrap().end, len);
                for pair in parts.windows(2) {
                    assert_eq!(pair[0].end, pair[1].start);
                }
                let sizes: Vec<usize> = parts.iter().map(Part::len).collect();
                assert!(sizes.iter().max().unwrap() - sizes.iter().min().unwrap() <= 1);
            }
        }
    }

    #[test]
    fn ten_into_three_is_4_3_3() {
        let sizes: Vec<usize> = split_evenly(10, 3).iter().map(Part::len).collect();
        assert_eq!(sizes, [4, 3, 3]);
    }

    #[test]
    fn primes_below_100() {
        assert_eq!((0..100).filter(|&n| is_prime(n)).count(), 25);
        assert!(!is_prime(-7) && !is_prime(1) && is_prime(2) && is_prime(97) && !is_prime(91));
    }

    #[test]
    fn every_strategy_matches_the_sequential_answer() {
        let numbers: Vec<i64> = (0..200_003).map(|i| (i * 7919) % 100_003 - 50_000).collect();
        let (expected, _) = run_sequential(&numbers, true);
        for strategy in Strategy::ALL {
            for threads in [1, 2, 3, 8, 17] {
                let config = RunConfig { threads, strategy, count_primes: true, slow_motion: false };
                let run = run_parallel(&numbers, config, &Progress::new(threads), &|_| {});
                assert_eq!(run.total, expected, "{strategy:?} with {threads} threads");
                assert_eq!(run.workers.len(), threads);
            }
        }
    }

    #[test]
    fn workers_get_different_os_thread_ids() {
        // Big enough that all four threads are alive at the same time
        // (a finished thread's id may be reused by the OS).
        let numbers = vec![1_i64; 4_000_000];
        let config = RunConfig { threads: 4, strategy: Strategy::PrivateTallies, count_primes: true, slow_motion: false };
        let run = run_parallel(&numbers, config, &Progress::new(4), &|_| {});
        let mut tids: Vec<u64> = run.workers.iter().map(|w| w.tid).collect();
        tids.sort();
        tids.dedup();
        assert_eq!(tids.len(), 4);
        assert_eq!(run.total.sum, 4_000_000);
    }
}
