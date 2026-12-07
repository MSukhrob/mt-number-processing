# Multi-threaded Number Processing

Operating Systems final project, Group 8.

A desktop app that splits a list of numbers into parts and gives each part to its own OS thread. Each thread computes the sum, even and odd counts, min, max and (optionally) the number of primes in its part. The app then merges the partial results and shows which thread handled which part: its OS thread id, the CPU cores it ran on, and when it started and finished. It also compares the run against the same job on one thread.

Written in Rust with [egui](https://github.com/emilk/egui). Builds on Windows and Linux.

![Workers view](docs/screenshots/02-workers.png)

## Team

| Member | Student ID | Role |
| --- | --- | --- |
| Sukhrob (group leader) | 202537508 | Architecture, threading engine, integration |
| Muso | 202537265 | Main window, input panel, live progress view |
| Jasurbek | 202537234 | Timeline and benchmark charts |
| Muhammadmuso | 202637351 | Number generation, file input, tests |
| Shohrukh | 202537040 | Linux testing, report, presentation |

## What it shows

| Screen | What you see |
| --- | --- |
| **Workers** | The list as one bar cut into parts, a live progress bar per thread, and a table: thread name, OS thread id, CPU core(s), index range, partial sum, even count, time. Above it: the combined result, the single-thread time, the speedup, and a check that both answers match. |
| **Timeline** | When each thread was created, when it started running and when it finished, next to the same job on one thread. |
| **Benchmark** | Speedup for 1, 2, 3, 4, 6, 8, 12, 16, 24 and 32 threads (median of 5 runs each), against perfect scaling and the number of logical CPUs. |
| **How it works** | The six steps of a run and what to look for. |

Options: generate numbers (count, range, seed), type them, or load a `.txt`/`.csv` file; 2 to 32 threads; count primes to make the work CPU-heavy; keep results private per thread, or share one total behind a `Mutex` or atomics; slow motion to watch the threads fill in.

| Timeline | Benchmark |
| --- | --- |
| ![Timeline](docs/screenshots/03-timeline.png) | ![Benchmark](docs/screenshots/04-benchmark.png) |

## How a run works

1. The window starts a **coordinator** thread, so the window itself never blocks.
2. The coordinator prepares the list once. All threads read this one copy; nothing is duplicated.
3. `split_evenly` cuts the list into *k* parts whose sizes differ by at most one.
4. One OS thread per part is created with `thread::Builder` (named `worker-0`, `worker-1`, ...). Each borrows its own slice.
5. Each worker builds a `Tally` of its part and updates a progress counter the window reads every frame.
6. The coordinator joins every worker, merges the tallies, then runs the same job on one thread to verify the answer and measure the speedup.

All of the threading is in [`src/engine.rs`](src/engine.rs).

| File | Purpose |
| --- | --- |
| `src/engine.rs` | Splitting, worker threads, merging, benchmark, unit tests |
| `src/os.rs` | Asks the OS for the thread id and current CPU (Win32 / Linux syscalls) |
| `src/input.rs` | Seeded generator and text parser |
| `src/app.rs` | Window state and the coordinator thread |
| `src/views.rs` | Workers, timeline, benchmark and notes tabs |
| `src/kit.rs`, `src/theme.rs` | Hand-drawn widgets, colours and fonts |

## Build and run

You need Rust 1.92 or newer ([rustup.rs](https://rustup.rs)).

```sh
cargo run --release
cargo test --release
```

**Windows:** this needs the "Desktop development with C++" build tools from Visual Studio. The program is `target\release\mt-number-processing.exe`.

**Linux:** this needs a C linker (`sudo apt install build-essential` on Ubuntu/Debian). To run the window you need OpenGL and X11 or Wayland, which every desktop install already has. On a minimal system, add `libgl1 libxkbcommon0 libxcursor1 libxrandr2 libxi6`. The program is `target/release/mt-number-processing`.

Prebuilt Windows and Linux binaries are attached to every CI run under **Actions → build → Artifacts**.

`--screenshots <folder>` runs a scripted demo and saves the PNGs used in this README.

## Fonts

IBM Plex Sans and IBM Plex Mono, under the SIL Open Font License ([assets/fonts/OFL-IBM-Plex.txt](assets/fonts/OFL-IBM-Plex.txt)).
