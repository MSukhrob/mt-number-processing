//! Window state and the coordinator thread.
//!
//! Three kinds of thread exist while the app runs:
//!   * the WINDOW thread: draws the UI ~60 times a second and never does heavy work;
//!   * one COORDINATOR thread per job: prepares the data, runs the engine, reports back;
//!   * the WORKER threads, created by the engine (see engine.rs).
//! The coordinator talks to the window through an mpsc channel (`Msg`).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Stroke, Ui};

use crate::engine::{self, BenchPoint, ParallelRun, Part, Progress, RunConfig, Strategy, Tally, WorkerEvent};
use crate::input::{self, GenSpec};
use crate::kit::{self, caps, group_usize, muted, section};
use crate::os;
use crate::shots::ShotScript;
use crate::theme::*;
use crate::views;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Generate,
    Type,
    File,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Workers,
    Timeline,
    Benchmark,
    Notes,
}

/// Everything a finished run produced.
pub struct RunResult {
    pub config: RunConfig,
    pub len: usize,
    pub parallel: ParallelRun,
    /// The same job on one thread: the reference answer and the baseline time.
    pub sequential: Option<(Tally, Duration)>,
}

impl RunResult {
    pub fn verified(&self) -> Option<bool> {
        self.sequential.map(|(t, _)| t == self.parallel.total)
    }
    pub fn speedup(&self) -> Option<f64> {
        let (_, seq) = self.sequential?;
        (!self.config.slow_motion).then(|| seq.as_secs_f64() / self.parallel.wall.as_secs_f64())
    }
}

#[derive(Default)]
pub struct Bench {
    pub baseline: Option<Duration>,
    pub points: Vec<BenchPoint>,
    pub len: usize,
    pub count_primes: bool,
    pub running: bool,
    pub planned: usize,
}

/// What a worker told us when it started (shown before the run is over).
#[derive(Clone)]
pub struct LiveWorker {
    pub tid: u64,
    pub cpu: Option<u32>,
}

pub struct LogLine {
    pub at: Duration,
    pub worker: Option<usize>,
    pub who: String,
    pub text: String,
}

enum Msg {
    Log(Duration, String),
    Generated(GenSpec, Arc<Vec<i64>>),
    Worker(WorkerEvent),
    RunDone(Box<RunResult>),
    BenchBaseline(Duration),
    BenchPoint(BenchPoint),
    BenchDone,
}

/// Data for a job: already in memory, or still to be generated.
enum DataRequest {
    Ready(Arc<Vec<i64>>),
    Generate(GenSpec),
}

impl DataRequest {
    fn len(&self) -> usize {
        match self {
            DataRequest::Ready(v) => v.len(),
            DataRequest::Generate(spec) => spec.count,
        }
    }
}

pub struct Job {
    rx: Receiver<Msg>,
    pub progress: Arc<Progress>,
    pub parts: Vec<Part>,
    pub live: Vec<Option<LiveWorker>>,
    pub is_bench: bool,
}

pub struct App {
    // inputs
    pub source: Source,
    pub spec: GenSpec,
    pub typed: String,
    pub file: Option<(String, Arc<Vec<i64>>)>,
    file_loader: Option<Receiver<Result<(String, Arc<Vec<i64>>), String>>>,
    pub threads: usize,
    pub strategy: Strategy,
    pub count_primes: bool,
    pub slow_motion: bool,
    // state
    generated: Option<(GenSpec, Arc<Vec<i64>>)>,
    pub job: Option<Job>,
    pub run: Option<RunResult>,
    pub bench: Bench,
    pub log: Vec<LogLine>,
    pub tab: Tab,
    pub error: Option<String>,
    pub pid: u32,
    pub cpus: usize,
    shots: Option<ShotScript>,
}

impl App {
    pub fn new(screenshot_dir: Option<PathBuf>) -> Self {
        App {
            source: Source::Generate,
            spec: GenSpec { count: 10_000_000, low: 1, high: 1_000_000, seed: 2026 },
            typed: "4 8 15 16 23 42\n7 1 9 12 30 5".into(),
            file: None,
            file_loader: None,
            threads: 4,
            strategy: Strategy::PrivateTallies,
            count_primes: false,
            slow_motion: false,
            generated: None,
            job: None,
            run: None,
            bench: Bench::default(),
            log: Vec::new(),
            tab: Tab::Workers,
            error: None,
            pid: os::process_id(),
            cpus: os::logical_cpus(),
            shots: screenshot_dir.map(ShotScript::new),
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// How many numbers the next run will see, if we know already.
    pub fn planned_len(&self) -> Option<usize> {
        match self.source {
            Source::Generate => Some(self.spec.count),
            Source::Type => input::parse_list(&self.typed).ok().map(|v| v.len()),
            Source::File => self.file.as_ref().map(|(_, v)| v.len()),
        }
    }

    /// The parts the next run would use (shown before anything runs).
    pub fn planned_parts(&self) -> Vec<Part> {
        let len = self.planned_len().unwrap_or(0);
        engine::split_evenly(len, self.threads.min(len.max(1)))
    }

    fn data_request(&self) -> Result<DataRequest, String> {
        match self.source {
            Source::Generate => match &self.generated {
                Some((spec, data)) if *spec == self.spec => Ok(DataRequest::Ready(data.clone())),
                _ => Ok(DataRequest::Generate(self.spec)),
            },
            Source::Type => input::parse_list(&self.typed).map(|v| DataRequest::Ready(Arc::new(v))),
            Source::File => match &self.file {
                Some((_, data)) => Ok(DataRequest::Ready(data.clone())),
                None => Err("Choose a file first.".into()),
            },
        }
    }

    // ───────────── starting jobs ─────────────

    pub fn start_run(&mut self) {
        let request = match self.data_request() {
            Ok(r) => r,
            Err(e) => return self.error = Some(e),
        };
        self.error = None;
        let len = request.len();
        let config = RunConfig {
            threads: self.threads.min(len).max(1),
            strategy: self.strategy,
            count_primes: self.count_primes,
            slow_motion: self.slow_motion,
        };
        let progress = Arc::new(Progress::new(config.threads));
        let (tx, rx) = channel();
        let shared = progress.clone();
        let started = Instant::now();
        thread::Builder::new()
            .name("coordinator".into())
            .spawn(move || coordinate_run(request, config, &shared, &Reporter { tx, started }))
            .expect("could not start the coordinator thread");

        self.log.clear();
        self.run = None;
        self.tab = if self.tab == Tab::Benchmark || self.tab == Tab::Notes { Tab::Workers } else { self.tab };
        self.job = Some(Job {
            rx,
            progress,
            parts: engine::split_evenly(len, config.threads),
            live: vec![None; config.threads],
            is_bench: false,
        });
    }

    pub fn start_bench(&mut self) {
        let request = match self.data_request() {
            Ok(r) => r,
            Err(e) => return self.error = Some(e),
        };
        self.error = None;
        let len = request.len();
        let counts: Vec<usize> = engine::BENCH_THREADS.iter().copied().filter(|&t| t <= len.max(1)).collect();
        let count_primes = self.count_primes;
        let progress = Arc::new(Progress::new(0));
        let (tx, rx) = channel();
        let shared = progress.clone();
        let planned = counts.len();
        let started = Instant::now();
        thread::Builder::new()
            .name("coordinator".into())
            .spawn(move || coordinate_bench(request, counts, count_primes, &shared, &Reporter { tx, started }))
            .expect("could not start the coordinator thread");

        self.bench = Bench { len, count_primes, running: true, planned, ..Bench::default() };
        self.tab = Tab::Benchmark;
        self.log.clear();
        self.job = Some(Job { rx, progress, parts: Vec::new(), live: Vec::new(), is_bench: true });
    }

    pub fn stop(&mut self) {
        if let Some(job) = &self.job {
            job.progress.stop.store(true, Relaxed);
        }
    }

    fn open_file(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("Numbers", &["txt", "csv"]).pick_file() else { return };
        let (tx, rx) = channel();
        self.file_loader = Some(rx);
        self.error = None;
        thread::Builder::new()
            .name("file-loader".into())
            .spawn(move || {
                let name = path.file_name().map_or("file".into(), |n| n.to_string_lossy().into_owned());
                let result = std::fs::read_to_string(&path)
                    .map_err(|e| format!("Could not read {name}: {e}"))
                    .and_then(|text| input::parse_list(&text).map_err(|e| format!("{name}: {e}")))
                    .map(|numbers| (name, Arc::new(numbers)));
                let _ = tx.send(result);
            })
            .expect("could not start the file loader");
    }

    // ───────────── receiving results ─────────────

    fn poll(&mut self) {
        if let Some(rx) = &self.file_loader {
            if let Ok(result) = rx.try_recv() {
                match result {
                    Ok(file) => self.file = Some(file),
                    Err(e) => self.error = Some(e),
                }
                self.file_loader = None;
            }
        }

        let Some(job) = &mut self.job else { return };
        let mut finished = false;
        while let Ok(msg) = job.rx.try_recv() {
            match msg {
                Msg::Log(at, text) => self.log.push(LogLine { at, worker: None, who: "coordinator".into(), text }),
                Msg::Generated(spec, data) => self.generated = Some((spec, data)),
                Msg::Worker(event) => {
                    let (i, name, at, text) = match &event {
                        WorkerEvent::Started { part, name, tid, cpu, at } => {
                            job.live[part.index] = Some(LiveWorker { tid: *tid, cpu: *cpu });
                            let cpu = cpu.map_or("n/a".into(), |c| c.to_string());
                            let text = format!(
                                "started    on CPU {cpu:<3} thread ID {tid:<7} numbers {}",
                                kit::range(part.start, part.end)
                            );
                            (part.index, name.clone(), *at, text)
                        }
                        WorkerEvent::Finished { part, name, cpus, at } => {
                            let text = format!("finished   {} numbers   CPUs used: {}", group_usize(part.len()), kit::cpu_path_full(cpus));
                            (part.index, name.clone(), *at, text)
                        }
                    };
                    self.log.push(LogLine { at, worker: Some(i), who: name, text });
                }
                Msg::RunDone(result) => {
                    self.run = Some(*result);
                    finished = true;
                }
                Msg::BenchBaseline(d) => self.bench.baseline = Some(d),
                Msg::BenchPoint(p) => self.bench.points.push(p),
                Msg::BenchDone => {
                    self.bench.running = false;
                    finished = true;
                }
            }
        }
        if finished {
            self.job = None;
        }
    }

    // ───────────── drawing ─────────────

    fn top_bar(&mut self, ui: &mut Ui) {
        egui::Panel::top("top")
            .exact_size(54.0)
            .frame(Frame::new().fill(SHEET).inner_margin(Margin::symmetric(20, 0)).stroke(Stroke::new(1.0, RULE)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new("Multi-threaded Number Processing").font(sans_bold(16.0)).color(INK));
                    ui.label(RichText::new("Group 8  ·  Operating Systems").font(sans(13.0)).color(INK_FAINT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (text, color) = match &self.job {
                            Some(job) if job.is_bench => {
                                (format!("comparing {}/{}", self.bench.points.len(), self.bench.planned), ACCENT)
                            }
                            Some(job) => {
                                let done: usize = job.progress.done.iter().map(|d| d.load(Relaxed)).sum();
                                let total: usize = job.parts.iter().map(Part::len).sum::<usize>().max(1);
                                (format!("running {:.0}%", 100.0 * done as f64 / total as f64), ACCENT)
                            }
                            None => ("ready".into(), GOOD),
                        };
                        ui.label(RichText::new(text).font(mono(12.0)).color(color));
                        let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot.center(), 3.5, color);
                        ui.add_space(14.0);
                        let info = format!("Process ID {}   ·   {} CPU threads   ·   {}", self.pid, self.cpus, os::platform());
                        ui.label(RichText::new(info).font(mono(12.0)).color(INK_SOFT));
                    });
                });
            });
    }

    fn controls(&mut self, ui: &mut Ui) {
        egui::Panel::left("controls")
            .exact_size(304.0)
            .resizable(false)
            .frame(Frame::new().fill(SHEET).inner_margin(Margin::same(20)).stroke(Stroke::new(1.0, RULE)))
            .show(ui, |ui| {
                // The buttons stay pinned at the bottom; the settings scroll above them.
                let buttons = if self.error.is_some() { 150.0 } else { 104.0 };
                egui::ScrollArea::vertical()
                    .max_height(ui.available_height() - buttons)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_enabled_ui(!self.busy(), |ui| self.input_section(ui));
                        ui.add_space(4.0);
                        ui.add_enabled_ui(!self.busy(), |ui| self.thread_section(ui));
                        ui.add_space(4.0);
                        ui.add_enabled_ui(!self.busy(), |ui| self.work_section(ui));
                    });
                kit::hrule(ui, RULE);
                ui.add_space(10.0);
                self.action_buttons(ui);
            });
    }

    fn input_section(&mut self, ui: &mut Ui) {
        section(ui, "1. Numbers");
        kit::segmented(ui, &mut self.source, &[(Source::Generate, "Random"), (Source::Type, "Type"), (Source::File, "File")]);
        ui.add_space(4.0);
        match self.source {
            Source::Generate => {
                egui::Grid::new("gen").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    muted(ui, "How many");
                    ui.add(
                        egui::DragValue::new(&mut self.spec.count)
                            .range(1..=input::MAX_COUNT)
                            .speed(10_000.0)
                            .custom_formatter(|n, _| group_usize(n as usize)),
                    );
                    ui.end_row();
                    muted(ui, "");
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (label, n) in [("10k", 10_000), ("1M", 1_000_000), ("10M", 10_000_000), ("50M", 50_000_000)] {
                            if kit::chip(ui, label, self.spec.count == n).clicked() {
                                self.spec.count = n;
                            }
                        }
                    });
                    ui.end_row();
                    muted(ui, "Between");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut self.spec.low).range(-1_000_000_000..=1_000_000_000).speed(10.0));
                        muted(ui, "and");
                        ui.add(egui::DragValue::new(&mut self.spec.high).range(-1_000_000_000..=1_000_000_000).speed(10.0));
                    });
                    ui.end_row();
                    muted(ui, "Seed");
                    ui.add(egui::DragValue::new(&mut self.spec.seed).speed(1.0))
                        .on_hover_text("The same seed always gives the same random list.");
                    ui.end_row();
                });
            }
            Source::Type => {
                ui.add(
                    egui::TextEdit::multiline(&mut self.typed)
                        .font(mono(13.0))
                        .desired_rows(6)
                        .desired_width(f32::INFINITY)
                        .hint_text("Numbers separated by spaces, commas or new lines"),
                );
                match input::parse_list(&self.typed) {
                    Ok(v) => muted(ui, format!("{} numbers", group_usize(v.len()))),
                    Err(e) => ui.label(RichText::new(e).font(sans(12.5)).color(BAD)),
                };
            }
            Source::File => {
                if kit::secondary_button(ui, "Choose a .txt or .csv file…", self.file_loader.is_none()).clicked() {
                    self.open_file();
                }
                match (&self.file, &self.file_loader) {
                    (_, Some(_)) => muted(ui, "Reading the file…"),
                    (Some((name, data)), None) => muted(ui, format!("{name}: {} numbers", group_usize(data.len()))),
                    (None, None) => muted(ui, "Whole numbers separated by spaces, commas or new lines."),
                };
            }
        }
    }

    fn thread_section(&mut self, ui: &mut Ui) {
        section(ui, "2. Threads");
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.threads.to_string()).font(mono_bold(26.0)).color(INK));
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(6.0);
                let len = self.planned_len().unwrap_or(0);
                let per = if self.threads > 0 { len / self.threads } else { 0 };
                muted(ui, format!("about {} numbers each", group_usize(per)));
            });
        });
        ui.spacing_mut().slider_width = ui.available_width() - 8.0;
        ui.add(egui::Slider::new(&mut self.threads, 2..=32).show_value(false));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for n in [2, 4, 8, self.cpus.min(32), 32] {
                if kit::chip(ui, &n.to_string(), self.threads == n).clicked() {
                    self.threads = n;
                }
            }
        });
        muted(ui, format!("Your CPU can run {} threads at the same time.", self.cpus));
    }

    fn work_section(&mut self, ui: &mut Ui) {
        section(ui, "3. What each thread does");
        muted(ui, "Adds up its numbers and counts the even ones (also odd, smallest, largest).");
        ui.checkbox(&mut self.count_primes, "Also count primes (more work)");
        ui.add_space(6.0);
        section(ui, "4. Where threads save results");
        kit::segmented(
            ui,
            &mut self.strategy,
            &[(Strategy::PrivateTallies, "Private"), (Strategy::SharedMutex, "Mutex"), (Strategy::SharedAtomics, "Atomic")],
        );
        muted(
            ui,
            match self.strategy {
                Strategy::PrivateTallies => "Each thread keeps its own result. We add them up at the end. Fastest.",
                Strategy::SharedMutex => "All threads write to one shared result, protected by a lock. They wait in line, so it is very slow.",
                Strategy::SharedAtomics => "All threads write to one shared result using atomic counters. No lock, but still slow.",
            },
        );
        ui.add_space(6.0);
        ui.checkbox(&mut self.slow_motion, "Slow motion (about 4 s per thread)");
    }

    fn action_buttons(&mut self, ui: &mut Ui) {
        match &self.job {
            Some(_) => {
                if kit::primary_button(ui, "Stop", true).clicked() {
                    self.stop();
                }
            }
            None => {
                if kit::primary_button(ui, "Run", true).clicked() {
                    self.start_run();
                }
                ui.add_space(2.0);
                if kit::secondary_button(ui, "Compare 1 to 32 threads", true).clicked() {
                    self.start_bench();
                }
            }
        }
        if let Some(e) = &self.error {
            ui.add_space(6.0);
            ui.label(RichText::new(e).font(sans(13.0)).color(BAD));
        }
    }

    fn event_log(&mut self, ui: &mut Ui) {
        egui::Panel::bottom("log")
            .resizable(true)
            .default_size(170.0)
            .min_size(80.0)
            .frame(Frame::new().fill(SHEET).inner_margin(Margin::symmetric(20, 10)).stroke(Stroke::new(1.0, RULE)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    caps(ui, "Log");
                    muted(ui, "what each thread did, with the time since you pressed the button");
                });
                egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    if self.log.is_empty() {
                        muted(ui, "Nothing yet. Each thread writes a line here when it starts and when it finishes.");
                    }
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for line in &self.log {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 14.0;
                            ui.label(RichText::new(format!("{:>10.3} ms", kit::ms(line.at))).font(mono(12.0)).color(INK_FAINT));
                            let color = line.worker.map_or(INK_SOFT, thread_color);
                            ui.label(RichText::new(format!("{:<11}", line.who)).font(mono_bold(12.0)).color(color));
                            ui.label(RichText::new(&line.text).font(mono(12.0)).color(INK));
                        });
                    }
                });
            });
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let tabs = [(Tab::Workers, "Workers"), (Tab::Timeline, "Timeline"), (Tab::Benchmark, "Compare"), (Tab::Notes, "How it works")];
        let (strip, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::hover());
        let mut x = strip.left();
        for (tab, label) in tabs {
            let galley = ui.painter().layout_no_wrap(label.to_owned(), sans_bold(14.0), INK);
            let rect = egui::Rect::from_min_size(egui::pos2(x, strip.top()), egui::vec2(galley.size().x + 4.0, strip.height()));
            let response = ui.interact(rect, ui.id().with(label), egui::Sense::click());
            let selected = self.tab == tab;
            let color = if selected || response.hovered() { INK } else { INK_FAINT };
            ui.painter().text(egui::pos2(rect.left() + 2.0, rect.center().y - 2.0), egui::Align2::LEFT_CENTER, label, sans_bold(14.0), color);
            if selected {
                let bar = egui::Rect::from_min_max(egui::pos2(rect.left(), strip.bottom() - 2.0), egui::pos2(rect.right(), strip.bottom()));
                ui.painter().rect_filled(bar, CornerRadius::ZERO, ACCENT);
            }
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.tab = tab;
            }
            x = rect.right() + 26.0;
        }
        ui.painter().hline(strip.x_range(), strip.bottom(), Stroke::new(1.0, RULE));
        ui.add_space(16.0);
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        if let Some(mut script) = self.shots.take() {
            if script.tick(self, ctx) {
                self.shots = Some(script);
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if self.job.is_some() || self.file_loader.is_some() || self.shots.is_some() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.top_bar(ui);
        self.controls(ui);
        self.event_log(ui);
        egui::CentralPanel::default().frame(Frame::new().fill(PAPER).inner_margin(Margin::symmetric(24, 12))).show(ui, |ui| {
            self.tabs(ui);
            match self.tab {
                Tab::Workers => views::workers(ui, self),
                Tab::Timeline => views::timeline(ui, self),
                Tab::Benchmark => views::benchmark(ui, self),
                Tab::Notes => views::notes(ui, self),
            }
        });
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        Color32::from(PAPER).to_normalized_gamma_f32()
    }
}

// ───────────── coordinator threads ─────────────

/// The coordinator's line back to the window. Every message is stamped with the
/// time since the job started, so log lines from all threads share one clock.
struct Reporter {
    tx: Sender<Msg>,
    started: Instant,
}

impl Reporter {
    fn log(&self, text: String) {
        let _ = self.tx.send(Msg::Log(self.started.elapsed(), text));
    }
    fn send(&self, msg: Msg) {
        let _ = self.tx.send(msg);
    }
}

fn prepare(request: DataRequest, tx: &Reporter) -> Arc<Vec<i64>> {
    match request {
        DataRequest::Ready(data) => data,
        DataRequest::Generate(spec) => {
            let clock = Instant::now();
            let data = Arc::new(input::generate(spec));
            tx.log(format!("made {} random numbers in {}", group_usize(data.len()), kit::time(clock.elapsed())));
            tx.send(Msg::Generated(spec, data.clone()));
            data
        }
    }
}

fn coordinate_run(request: DataRequest, config: RunConfig, progress: &Progress, tx: &Reporter) {
    let numbers = prepare(request, tx);
    tx.log(format!(
        "starting {} threads ({})",
        config.threads,
        config.strategy.label()
    ));

    let offset = tx.started.elapsed();
    let parallel = engine::run_parallel(&numbers, config, progress, &|mut event| {
        match &mut event {
            WorkerEvent::Started { at, .. } | WorkerEvent::Finished { at, .. } => *at += offset,
        }
        tx.send(Msg::Worker(event));
    });
    tx.log(format!(
        "all {} threads finished after {}; their results were added together",
        config.threads,
        kit::time(parallel.wall)
    ));

    let sequential = if parallel.stopped {
        tx.log("stopped".into());
        None
    } else {
        let (tally, took) = engine::run_sequential(&numbers, config.count_primes);
        tx.log(format!("same job with 1 thread took {}", kit::time(took)));
        Some((tally, took))
    };
    tx.send(Msg::RunDone(Box::new(RunResult { config, len: numbers.len(), parallel, sequential })));
}

fn coordinate_bench(request: DataRequest, counts: Vec<usize>, count_primes: bool, progress: &Progress, tx: &Reporter) {
    let numbers = prepare(request, tx);
    let baseline = engine::median_sequential(&numbers, count_primes);
    tx.log(format!("1 thread (no extra threads): {}", kit::time(baseline)));
    tx.send(Msg::BenchBaseline(baseline));
    for threads in counts {
        if progress.stop.load(Relaxed) {
            tx.log("stopped".into());
            break;
        }
        let point = engine::bench_point(&numbers, threads, count_primes);
        tx.log(format!(
            "{threads:>2} threads: {}  ({:.2}x as fast)",
            kit::time(point.median),
            baseline.as_secs_f64() / point.median.as_secs_f64()
        ));
        tx.send(Msg::BenchPoint(point));
    }
    tx.send(Msg::BenchDone);
}
