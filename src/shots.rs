//! `--screenshots <dir>`: drives the app through a fixed demo and saves a PNG of
//! each screen. Used to make the pictures in the README and the report.

use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;

use eframe::egui::{self, ColorImage, Event};

use crate::app::{App, Tab};
use crate::engine::{Part, Strategy};

pub struct ShotScript {
    dir: PathBuf,
    step: usize,
    frames: u32,
    pending: Option<&'static str>,
}

impl ShotScript {
    pub fn new(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        ShotScript { dir, step: 0, frames: 0, pending: None }
    }

    fn next(&mut self) {
        self.step += 1;
        self.frames = 0;
    }

    fn shoot(&mut self, ctx: &egui::Context, name: &'static str) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        self.pending = Some(name);
    }

    /// Called every frame. Returns false when the script is over.
    pub fn tick(&mut self, app: &mut App, ctx: &egui::Context) -> bool {
        if let Some(name) = self.pending {
            let image = ctx.input(|i| {
                i.raw.events.iter().find_map(|e| match e {
                    Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = image {
                save_png(&self.dir.join(name), &image);
                self.pending = None;
                self.next();
            }
            return true;
        }

        self.frames += 1;
        let idle = app.job.is_none();
        match self.step {
            0 => {
                app.spec.count = 10_000_000;
                app.spec.high = 100_000;
                app.threads = 6;
                app.count_primes = true;
                app.strategy = Strategy::PrivateTallies;
                app.slow_motion = true;
                app.start_run();
                self.next();
            }
            1 if live_fraction(app) > 0.45 => self.shoot(ctx, "01-live-run.png"),
            2 if idle => {
                app.slow_motion = false;
                app.start_run();
                self.next();
            }
            3 if idle && self.frames > 20 => self.shoot(ctx, "02-workers.png"),
            4 => {
                app.tab = Tab::Timeline;
                if self.frames > 10 {
                    self.shoot(ctx, "03-timeline.png");
                }
            }
            5 => {
                app.start_bench();
                self.next();
            }
            6 if idle && self.frames > 10 => self.shoot(ctx, "04-benchmark.png"),
            7 => {
                app.tab = Tab::Notes;
                if self.frames > 10 {
                    self.shoot(ctx, "05-how-it-works.png");
                }
            }
            8 => {
                app.count_primes = false;
                app.strategy = Strategy::SharedMutex;
                app.start_run();
                self.next();
            }
            9 if idle && self.frames > 20 => self.shoot(ctx, "06-shared-mutex.png"),
            10 => return false,
            _ => {}
        }
        true
    }
}

fn live_fraction(app: &App) -> f64 {
    let Some(job) = &app.job else { return 0.0 };
    let done: usize = job.progress.done.iter().map(|d| d.load(Relaxed)).sum();
    let total: usize = job.parts.iter().map(Part::len).sum();
    done as f64 / total.max(1) as f64
}

fn save_png(path: &std::path::Path, image: &ColorImage) {
    let Ok(file) = std::fs::File::create(path) else { return };
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), image.size[0] as u32, image.size[1] as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
    if let Ok(mut writer) = encoder.write_header() {
        let _ = writer.write_image_data(&bytes);
    }
}
