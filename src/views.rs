//! The four tabs of the main area. Charts are drawn by hand with egui's painter.

use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use eframe::egui::{self, Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::{App, RunResult};
use crate::engine::{Part, Strategy, WorkerReport};
use crate::kit::{self, Stat, caps, group, group_usize, muted};
use crate::theme::*;

// ───────────────────────────── Workers ─────────────────────────────

/// One table row, whatever stage the run is in.
struct Row {
    part: Part,
    name: String,
    tid: Option<u64>,
    cpu: String,
    cpu_full: String,
    done: usize,
    sum: String,
    evens: String,
    primes: String,
    time: String,
}

pub fn workers(ui: &mut Ui, app: &App) {
    let rows = collect_rows(app);
    let total_len: usize = rows.iter().map(|r| r.part.len()).sum();

    if let Some(run) = &app.run {
        summary(ui, run);
        ui.add_space(18.0);
    } else if app.job.is_none() {
        ui.label(RichText::new("Nothing has run yet.").font(sans_bold(16.0)).color(INK));
        muted(ui, "This is how the list will be split with the current settings. Press Run to start.");
        ui.add_space(14.0);
    } else {
        ui.label(RichText::new("Threads are working…").font(sans_bold(16.0)).color(INK));
        muted(ui, "Each bar fills up as its thread works through its part of the list.");
        ui.add_space(14.0);
    }

    caps(ui, "How the list is split");
    ui.add_space(2.0);
    partition_strip(ui, &rows, total_len);
    ui.add_space(18.0);
    caps(ui, "Threads");
    ui.add_space(2.0);
    let show_primes = app.run.as_ref().map_or(app.count_primes, |r| r.config.count_primes);
    worker_table(ui, &rows, show_primes);
}

fn collect_rows(app: &App) -> Vec<Row> {
    let dash = || "—".to_string();
    if let Some(job) = &app.job {
        if !job.is_bench {
            return job
                .parts
                .iter()
                .map(|&part| {
                    let live = job.live[part.index].clone();
                    Row {
                        part,
                        name: format!("worker-{}", part.index),
                        tid: live.as_ref().map(|l| l.tid),
                        cpu: live.as_ref().and_then(|l| l.cpu).map_or_else(dash, |c| c.to_string()),
                        cpu_full: live.and_then(|l| l.cpu).map_or_else(dash, |c| c.to_string()),
                        done: job.progress.done[part.index].load(Relaxed),
                        sum: dash(),
                        evens: dash(),
                        primes: dash(),
                        time: dash(),
                    }
                })
                .collect();
        }
    }
    if let Some(run) = &app.run {
        return run.parallel.workers.iter().map(|w| finished_row(w, run.config.strategy)).collect();
    }
    app.planned_parts()
        .into_iter()
        .map(|part| Row {
            part,
            name: format!("worker-{}", part.index),
            tid: None,
            cpu: dash(),
            cpu_full: dash(),
            done: 0,
            sum: dash(),
            evens: dash(),
            primes: dash(),
            time: dash(),
        })
        .collect()
}

fn finished_row(w: &WorkerReport, strategy: Strategy) -> Row {
    let shared = || "shared".to_string();
    Row {
        part: w.part,
        name: w.name.clone(),
        tid: Some(w.tid),
        cpu: kit::cpu_path(&w.cpus),
        cpu_full: kit::cpu_path_full(&w.cpus),
        done: w.processed,
        sum: w.tally.map_or_else(shared, |t| group(t.sum)),
        evens: w.tally.map_or_else(shared, |t| group(t.evens)),
        primes: w.tally.map_or_else(shared, |t| group(t.primes)),
        time: if strategy == Strategy::PrivateTallies || w.tally.is_none() {
            kit::time(w.finished_at - w.started_at)
        } else {
            String::new()
        },
    }
}

fn summary(ui: &mut Ui, run: &RunResult) {
    let t = run.parallel.total;
    let mut first = vec![
        Stat::new("Total sum", group(t.sum)).weight(2.0),
        Stat::new("Even numbers", group(t.evens)),
        Stat::new("Odd numbers", group(t.odds())),
        Stat::new("Smallest", if t.count > 0 { group(t.min) } else { "—".into() }),
        Stat::new("Largest", if t.count > 0 { group(t.max) } else { "—".into() }),
    ];
    if run.config.count_primes {
        first.push(Stat::new("Prime numbers", group(t.primes)));
    }
    kit::stat_row(ui, &first);
    ui.add_space(8.0);

    let threads = run.config.threads;
    let (seq_text, speed_text, speed_color) = match (run.sequential, run.speedup()) {
        (Some((_, seq)), Some(s)) => (kit::time(seq), kit::speedup(s), if s >= 1.0 { ACCENT } else { BAD }),
        (Some((_, seq)), None) => (kit::time(seq), "slow motion".into(), INK_FAINT),
        (None, _) => ("—".into(), "—".into(), INK_FAINT),
    };
    let (check, check_color) = match (run.parallel.stopped, run.verified()) {
        (true, _) => ("stopped".to_string(), INK_FAINT),
        (false, Some(true)) => ("yes, same as 1 thread".to_string(), GOOD),
        (false, Some(false)) => ("NO, different".to_string(), BAD),
        (false, None) => ("—".to_string(), INK_FAINT),
    };
    kit::stat_row(
        ui,
        &[
            Stat::new("Time, 1 thread", seq_text),
            Stat::new(format!("Time, {threads} threads"), kit::time(run.parallel.wall)),
            Stat::new("How much faster", speed_text).color(speed_color),
            Stat::new("Correct?", check).color(check_color).weight(1.4),
            Stat::new("Numbers", group_usize(run.len)).weight(1.4),
        ],
    );
}

/// The whole list as one bar, cut into the parts; each part fills as its thread works.
fn partition_strip(ui: &mut Ui, rows: &[Row], total_len: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 28.0));
    let painter = ui.painter();
    if total_len == 0 {
        painter.rect_stroke(bar, CornerRadius::same(2), Stroke::new(1.0, RULE), StrokeKind::Inside);
        return;
    }
    let mut x = bar.left();
    for row in rows {
        let w = bar.width() * row.part.len() as f32 / total_len as f32;
        let cell = Rect::from_min_size(pos2(x, bar.top()), vec2(w, bar.height()));
        let color = thread_color(row.part.index);
        let fraction = if row.part.len() == 0 { 0.0 } else { row.done as f32 / row.part.len() as f32 };
        kit::paint_bar(ui, cell, fraction, color);
        if w > 34.0 {
            let text_color = if fraction > 0.5 { SHEET } else { color };
            painter.text(cell.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, format!("w{}", row.part.index), mono_bold(11.0), text_color);
        }
        if row.part.index > 0 {
            painter.vline(x, bar.y_range(), Stroke::new(1.5, SHEET));
        }
        x += w;
    }
    painter.text(pos2(bar.left(), bar.bottom() + 5.0), Align2::LEFT_TOP, "first number", mono(11.0), INK_FAINT);
    painter.text(pos2(bar.right(), bar.bottom() + 5.0), Align2::RIGHT_TOP, format!("last number ({})", group_usize(total_len)), mono(11.0), INK_FAINT);
}

fn worker_table(ui: &mut Ui, rows: &[Row], show_primes: bool) {
    // (header, width, right-aligned). Width 0 = takes the leftover space.
    let mut cols: Vec<(&str, f32, bool)> = vec![
        ("Thread", 96.0, false),
        ("Thread ID", 84.0, false),
        ("CPU used", 96.0, false),
        ("Numbers (positions)", 172.0, false),
        ("Progress", 0.0, false),
        ("Sum", 128.0, true),
        ("Even", 84.0, true),
    ];
    if show_primes {
        cols.push(("Primes", 76.0, true));
    }
    cols.push(("Time", 76.0, true));

    let full = ui.available_width();
    let fixed: f32 = cols.iter().map(|c| c.1).sum::<f32>() + 12.0 * cols.len() as f32 + 10.0;
    let flex = (full - fixed).max(90.0);
    let widths: Vec<f32> = cols.iter().map(|c| if c.1 == 0.0 { flex } else { c.1 }).collect();
    let xs = |left: f32| -> Vec<f32> {
        let mut x = left + 10.0;
        widths.iter().map(|w| { let at = x; x += w + 12.0; at }).collect()
    };

    let (head, _) = ui.allocate_exact_size(vec2(full, 26.0), Sense::hover());
    for ((name, _, right), (x, w)) in cols.iter().zip(xs(head.left()).into_iter().zip(&widths)) {
        let (pos, align) = if *right { (pos2(x + w, head.center().y), Align2::RIGHT_CENTER) } else { (pos2(x, head.center().y), Align2::LEFT_CENTER) };
        ui.painter().text(pos, align, name.to_uppercase(), mono(10.0), INK_FAINT);
    }
    ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, RULE));

    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        for row in rows {
            let (rect, response) = ui.allocate_exact_size(vec2(full, 32.0), Sense::hover());
            let painter = ui.painter();
            if response.hovered() {
                painter.rect_filled(rect, CornerRadius::ZERO, RULE_SOFT);
            }
            let color = thread_color(row.part.index);
            let x = xs(rect.left());
            let cy = rect.center().y;
            let started = row.tid.is_some();
            let ink = if started { INK } else { INK_FAINT };

            painter.rect_filled(Rect::from_center_size(pos2(x[0] + 4.0, cy), vec2(8.0, 8.0)), CornerRadius::same(1), color);
            painter.text(pos2(x[0] + 16.0, cy), Align2::LEFT_CENTER, &row.name, mono_bold(12.5), if started { color } else { INK_FAINT });
            painter.text(pos2(x[1], cy), Align2::LEFT_CENTER, row.tid.map_or("—".into(), |t| t.to_string()), mono(12.5), ink);
            painter.text(pos2(x[2], cy), Align2::LEFT_CENTER, &row.cpu, mono(12.5), ink);
            painter.text(pos2(x[3], cy), Align2::LEFT_CENTER, kit::range(row.part.start, row.part.end), mono(12.5), INK_SOFT);

            let fraction = if row.part.len() == 0 { 1.0 } else { row.done as f32 / row.part.len() as f32 };
            let bar = Rect::from_min_size(pos2(x[4], cy - 3.0), vec2(widths[4] - 44.0, 6.0));
            kit::paint_bar(ui, bar, fraction, color);
            painter.text(pos2(x[4] + widths[4], cy), Align2::RIGHT_CENTER, format!("{:.0}%", fraction * 100.0), mono(11.5), INK_SOFT);

            let mut values = vec![&row.sum, &row.evens];
            if show_primes {
                values.push(&row.primes);
            }
            values.push(&row.time);
            for (i, value) in values.into_iter().enumerate() {
                let col = 5 + i;
                let faint = value == "shared" || value == "—";
                painter.text(pos2(x[col] + widths[col], cy), Align2::RIGHT_CENTER, value, mono(12.5), if faint { INK_FAINT } else { INK });
            }
            painter.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, RULE_SOFT));
            response.on_hover_text(format!(
                "{} handled {} numbers (positions {}).\nCPUs it ran on: {}",
                row.name,
                group_usize(row.part.len()),
                kit::range(row.part.start, row.part.end),
                row.cpu_full
            ));
        }
    });
}

// ───────────────────────────── Timeline ─────────────────────────────

pub fn timeline(ui: &mut Ui, app: &App) {
    let Some(run) = &app.run else {
        heading(ui, "When each thread ran", "Press Run first. The start and finish time of each thread appears here.");
        return;
    };
    heading(ui, "When each thread ran", "Time in milliseconds, from the moment the threads were started.");
    ui.add_space(6.0);
    legend(ui);
    ui.add_space(10.0);

    let workers = &run.parallel.workers;
    let wall = run.parallel.wall;
    let seq = run.sequential.map(|(_, d)| d).filter(|_| !run.config.slow_motion);
    let span = seq.map_or(wall, |s| s.max(wall)).as_secs_f32().max(1e-6) * 1.04;

    let row_h = 26.0;
    let label_w = 112.0;
    let height = 34.0 + row_h * (workers.len() as f32 + if seq.is_some() { 2.4 } else { 0.8 }) + 10.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    let plot = Rect::from_min_max(pos2(rect.left() + label_w, rect.top() + 24.0), pos2(rect.right() - 16.0, rect.bottom()));
    let x_of = |d: Duration| plot.left() + plot.width() * d.as_secs_f32() / span;

    // Time axis.
    let step = nice_step(span * 1000.0 / 6.0);
    let mut tick = 0.0;
    while tick <= span * 1000.0 {
        let x = x_of(Duration::from_secs_f32(tick / 1000.0));
        painter.vline(x, plot.y_range(), Stroke::new(1.0, RULE_SOFT));
        painter.text(pos2(x, rect.top() + 4.0), Align2::CENTER_TOP, format_ms(tick), mono(11.0), INK_FAINT);
        tick += step;
    }

    for (i, w) in workers.iter().enumerate() {
        let y = plot.top() + row_h * (i as f32 + 0.5);
        let color = thread_color(w.part.index);
        painter.text(pos2(rect.left(), y), Align2::LEFT_CENTER, &w.name, mono_bold(12.0), color);
        // Thin line: asked for, not yet running.
        painter.line_segment([pos2(x_of(w.spawned_at), y), pos2(x_of(w.started_at), y)], Stroke::new(1.5, tint(color, 0.45)));
        painter.circle_filled(pos2(x_of(w.spawned_at), y), 2.5, tint(color, 0.45));
        // Thick bar: working.
        let bar = Rect::from_min_max(pos2(x_of(w.started_at), y - 6.0), pos2(x_of(w.finished_at).max(x_of(w.started_at) + 2.0), y + 6.0));
        painter.rect_filled(bar, CornerRadius::same(1), color);
    }

    // Join line.
    let jx = x_of(wall);
    let rows_bottom = plot.top() + row_h * workers.len() as f32;
    dashed_vline(&painter, jx, plot.top() - 4.0, rows_bottom + 18.0, INK);
    painter.text(pos2(jx + 6.0, rows_bottom + 18.0), Align2::LEFT_BOTTOM, format!("all done after {}", kit::time(wall)), mono(11.0), INK);

    if let Some(seq) = seq {
        let y = rows_bottom + row_h * 1.75;
        painter.hline(plot.left() - label_w..=plot.right(), rows_bottom + row_h * 1.0, Stroke::new(1.0, RULE));
        painter.text(pos2(rect.left(), y), Align2::LEFT_CENTER, "1 thread", mono_bold(12.0), INK_SOFT);
        let bar = Rect::from_min_max(pos2(x_of(Duration::ZERO), y - 6.0), pos2(x_of(seq), y + 6.0));
        painter.rect_filled(bar, CornerRadius::same(1), INK_FAINT);
        let text = format!("same job with 1 thread: {}", kit::time(seq));
        if bar.width() > 300.0 {
            painter.text(pos2(bar.right() - 8.0, y), Align2::RIGHT_CENTER, text, mono(11.0), SHEET);
        } else {
            painter.text(pos2(bar.right() + 6.0, y), Align2::LEFT_CENTER, text, mono(11.0), INK_SOFT);
        }
    }

    ui.add_space(14.0);
    let delays: Vec<f64> = workers.iter().map(|w| kit::ms(w.started_at - w.spawned_at)).collect();
    let avg = delays.iter().sum::<f64>() / delays.len().max(1) as f64;
    let max = delays.iter().cloned().fold(0.0, f64::max);
    let moves: usize = workers.iter().map(|w| w.cpus.len().saturating_sub(1)).sum();
    let first = workers.iter().min_by_key(|w| w.started_at).map(|w| w.name.clone()).unwrap_or_default();
    let last = workers.iter().max_by_key(|w| w.finished_at).map(|w| w.name.clone()).unwrap_or_default();
    kit::stat_row(
        ui,
        &[
            Stat::new("Wait to start, average", format!("{avg:.3} ms")),
            Stat::new("Wait to start, longest", format!("{max:.3} ms")),
            Stat::new("Moves to another CPU", moves.to_string()),
            Stat::new("Started first", first),
            Stat::new("Finished last", last),
        ],
    );
    ui.add_space(6.0);
    muted(ui, "Wait to start: the time between creating a thread and the moment it really starts working. The operating system decides which thread runs first, so the order changes every run.");
}

fn legend(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
    let p = ui.painter();
    let y = rect.center().y;
    let mut x = rect.left();
    p.circle_filled(pos2(x + 2.0, y), 2.5, tint(INK, 0.45));
    p.line_segment([pos2(x + 2.0, y), pos2(x + 26.0, y)], Stroke::new(1.5, tint(INK, 0.45)));
    x += 34.0;
    let r = p.text(pos2(x, y), Align2::LEFT_CENTER, "created, waiting for a CPU", sans(12.5), INK_SOFT);
    x = r.right() + 22.0;
    p.rect_filled(Rect::from_min_size(pos2(x, y - 5.0), vec2(26.0, 10.0)), CornerRadius::same(1), INK_SOFT);
    x += 34.0;
    let r = p.text(pos2(x, y), Align2::LEFT_CENTER, "working on its part", sans(12.5), INK_SOFT);
    x = r.right() + 22.0;
    dashed_vline(p, x + 2.0, y - 7.0, y + 7.0, INK);
    p.text(pos2(x + 10.0, y), Align2::LEFT_CENTER, "all threads done", sans(12.5), INK_SOFT);
}

// ───────────────────────────── Benchmark ─────────────────────────────

pub fn benchmark(ui: &mut Ui, app: &App) {
    let b = &app.bench;
    let sub = if b.points.is_empty() && !b.running {
        "Press \"Compare 1 to 32 threads\". The same list is processed with 1, 2, 3, 4, 6, 8, 12, 16, 24 and 32 threads.".to_string()
    } else {
        format!(
            "{} numbers{}. Each point is the middle result of 5 runs. 2x means twice as fast as 1 thread.",
            group_usize(b.len),
            if b.count_primes { ", counting prime numbers" } else { "" }
        )
    };
    heading(ui, "How much faster with more threads", &sub);
    ui.add_space(12.0);
    let Some(baseline) = b.baseline else {
        if b.running {
            muted(ui, "Timing 1 thread first…");
        }
        return;
    };

    let speedups: Vec<f64> = b.points.iter().map(|p| baseline.as_secs_f64() / p.median.as_secs_f64()).collect();
    let best = speedups.iter().cloned().fold(0.0, f64::max);
    let best_threads = b.points.iter().zip(&speedups).find(|(_, s)| **s == best).map(|(p, _)| p.threads);

    let all: Vec<usize> = crate::engine::BENCH_THREADS.iter().copied().filter(|&t| t <= b.len.max(1)).collect();
    let height = (ui.available_height() - 110.0).clamp(240.0, 420.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    let plot = Rect::from_min_max(pos2(rect.left() + 46.0, rect.top() + 34.0), pos2(rect.right() - 24.0, rect.bottom() - 34.0));

    let top = (best * 1.25).max(app.cpus.min(12) as f64 * 0.75).max(2.0).ceil();
    let y_of = |s: f64| plot.bottom() - plot.height() * (s / top) as f32;
    let slot = plot.width() / all.len() as f32;
    let x_of = |i: usize| plot.left() + slot * (i as f32 + 0.5);

    // Grid + y axis.
    let ystep = nice_step(top as f32 / 5.0) as f64;
    let mut s = 0.0;
    while s <= top + 1e-9 {
        let y = y_of(s);
        painter.hline(plot.x_range(), y, Stroke::new(1.0, if s == 0.0 { RULE } else { RULE_SOFT }));
        painter.text(pos2(plot.left() - 8.0, y), Align2::RIGHT_CENTER, format!("{s:.0}x"), mono(11.0), INK_FAINT);
        s += ystep;
    }
    // x axis labels.
    for (i, t) in all.iter().enumerate() {
        painter.text(pos2(x_of(i), plot.bottom() + 8.0), Align2::CENTER_TOP, t.to_string(), mono(12.0), INK_SOFT);
    }
    painter.text(pos2(plot.right(), plot.bottom() + 22.0), Align2::RIGHT_TOP, "threads", mono(11.0), INK_FAINT);

    // CPU count marker.
    if let Some(i) = all.iter().position(|&t| t >= app.cpus) {
        let x = if all[i] == app.cpus { x_of(i) } else if i > 0 { (x_of(i - 1) + x_of(i)) / 2.0 } else { x_of(0) };
        dashed_vline(&painter, x, plot.top(), plot.bottom(), INK_SOFT);
        painter.text(pos2(x + 6.0, plot.bottom() - 6.0), Align2::LEFT_BOTTOM, format!("{} CPU threads", app.cpus), mono(11.0), INK_SOFT);
    }

    // Ideal: n threads = n times faster. Stops where it leaves the chart.
    let mut ideal: Vec<Pos2> = Vec::new();
    for (i, &t) in all.iter().enumerate() {
        let t = t as f64;
        if t <= top {
            ideal.push(pos2(x_of(i), y_of(t)));
        } else {
            if i > 0 {
                let prev = all[i - 1] as f64;
                let f = ((top - prev) / (t - prev)) as f32;
                ideal.push(pos2(x_of(i - 1) + (x_of(i) - x_of(i - 1)) * f, y_of(top)));
            }
            break;
        }
    }
    painter.add(Shape::dashed_line(&ideal, Stroke::new(1.0, INK_FAINT), 5.0, 4.0));

    // Legend, top left.
    let ly = rect.top() + 8.0;
    let lx = plot.left() + 12.0;
    painter.line_segment([pos2(lx, ly), pos2(lx + 24.0, ly)], Stroke::new(2.0, ACCENT));
    painter.circle(pos2(lx + 12.0, ly), 3.0, SHEET, Stroke::new(2.0, ACCENT));
    let r = painter.text(pos2(lx + 32.0, ly), Align2::LEFT_CENTER, "measured", sans(12.5), INK_SOFT);
    let lx = r.right() + 22.0;
    painter.add(Shape::dashed_line(&[pos2(lx, ly), pos2(lx + 24.0, ly)], Stroke::new(1.0, INK_FAINT), 5.0, 4.0));
    painter.text(pos2(lx + 32.0, ly), Align2::LEFT_CENTER, "ideal: n threads = n times faster", sans(12.5), INK_SOFT);
    // Baseline 1x.
    painter.hline(plot.x_range(), y_of(1.0), Stroke::new(1.0, INK_SOFT));
    painter.text(pos2(plot.right(), y_of(1.0) - 3.0), Align2::RIGHT_BOTTOM, "1x = same speed as 1 thread", mono(11.0), INK_SOFT);

    // Measured.
    let measured: Vec<Pos2> = speedups.iter().enumerate().map(|(i, &s)| pos2(x_of(i), y_of(s))).collect();
    if measured.len() > 1 {
        painter.add(Shape::line(measured.clone(), Stroke::new(2.0, ACCENT)));
    }
    for (i, p) in measured.iter().enumerate() {
        let is_best = Some(b.points[i].threads) == best_threads;
        painter.circle(*p, if is_best { 5.0 } else { 3.5 }, if is_best { ACCENT } else { SHEET }, Stroke::new(2.0, ACCENT));
        painter.text(*p + vec2(0.0, -10.0), Align2::CENTER_BOTTOM, kit::speedup(speedups[i]), mono_bold(11.5), if is_best { ACCENT } else { INK });
    }

    ui.add_space(10.0);
    if let (Some(t), false) = (best_threads, b.running) {
        let first = speedups.first().copied().unwrap_or(1.0);
        kit::stat_row(
            ui,
            &[
                Stat::new("Time, 1 thread", kit::time(baseline)),
                Stat::new("With 1 worker thread", format!("{first:.2}x")),
                Stat::new("Best result", format!("{best:.2}x with {t} threads")).color(ACCENT).weight(1.6),
                Stat::new("Speed per thread", format!("{:.0}%", 100.0 * best / t as f64)),
            ],
        );
    }
}

// ───────────────────────────── Notes ─────────────────────────────

pub fn notes(ui: &mut Ui, app: &App) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.set_max_width(760.0);
        heading(ui, "What happens when you press Run", "The file where each step lives is in brackets.");
        let steps = [
            ("The window stays free.", "The window does not do the counting itself. It starts one helper thread (the coordinator) and keeps drawing, so it never freezes. [app.rs]"),
            ("The list is made once.", "Random, typed in, or read from a file. All threads read this same list. Threads of one program share memory, so the list is not copied. [input.rs]"),
            ("The list is cut into equal parts.", "One part per thread. 10 numbers for 3 threads gives parts of 4, 3 and 3. [engine.rs, split_evenly]"),
            ("One thread per part.", "Each thread is a real operating-system thread named worker-0, worker-1, and so on. It works only on its own part. [engine.rs, run_parallel]"),
            ("Each thread counts its part.", "It adds up its numbers and counts the even ones (and primes, if turned on). It keeps the answer to itself until it is done. [engine.rs, worker]"),
            ("Wait, then add up.", "The coordinator waits until every thread is finished (join) and adds their answers together. Then it does the same job with 1 thread, to check the answer and to see how much faster the threads were."),
        ];
        for (i, (title, body)) in steps.iter().enumerate() {
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(format!("{:02}", i + 1)).font(mono_bold(13.0)).color(ACCENT));
                ui.vertical(|ui| {
                    ui.label(RichText::new(*title).font(sans_bold(14.0)).color(INK));
                    ui.label(RichText::new(*body).font(sans(13.5)).color(INK_SOFT));
                });
            });
            ui.add_space(6.0);
        }

        ui.add_space(12.0);
        heading(ui, "Things to notice", "");
        let facts = [
            format!("All threads belong to one program (process ID {}), but each thread has its own thread ID.", app.pid),
            "The CPU column can show 3 -> 9. That means the operating system moved the thread to another CPU while it was working.".into(),
            "With only 10,000 numbers, threads are slower than 1 thread. Creating a thread takes longer than adding 10,000 numbers.".into(),
            format!("Past {} threads it stops getting faster. The CPU cannot run more threads at once, so they take turns.", app.cpus),
            "Mutex mode is very slow. Every number waits for the lock, so the threads stand in line. Atomic mode has no lock, but is still slow.".into(),
            "Turn on prime numbers to give each thread more work. That is where more threads help the most.".into(),
        ];
        for fact in facts {
            ui.horizontal_top(|ui| {
                ui.label(RichText::new("–").font(sans(13.5)).color(INK_FAINT));
                ui.label(RichText::new(fact).font(sans(13.5)).color(INK));
            });
        }

        ui.add_space(12.0);
        heading(ui, "Why Rust and not Python", "");
        ui.label(
            RichText::new(
                "In normal Python, only one thread can run Python code at a time (because of the GIL lock), so adding numbers does not get faster with more threads. \
                 Rust threads have no such lock and really run at the same time on different CPUs. \
                 Rust also will not compile a program where two threads could change the same data without protection.",
            )
            .font(sans(13.5))
            .color(INK),
        );
    });
}

// ───────────────────────────── helpers ─────────────────────────────

fn heading(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).font(sans_bold(17.0)).color(INK));
    if !subtitle.is_empty() {
        muted(ui, subtitle);
    }
}

fn dashed_vline(painter: &egui::Painter, x: f32, y0: f32, y1: f32, color: Color32) {
    painter.add(Shape::dashed_line(&[pos2(x, y0), pos2(x, y1)], Stroke::new(1.0, color), 4.0, 3.0));
}

/// 1, 2 or 5 times a power of ten, at least `raw`.
fn nice_step(raw: f32) -> f32 {
    let raw = raw.max(1e-6);
    let pow = 10f32.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * pow).find(|s| *s >= raw).unwrap_or(10.0 * pow)
}

fn format_ms(ms: f32) -> String {
    if ms >= 1000.0 {
        format!("{:.1} s", ms / 1000.0)
    } else if ms >= 10.0 || ms == 0.0 {
        format!("{ms:.0} ms")
    } else {
        format!("{ms:.1} ms")
    }
}
