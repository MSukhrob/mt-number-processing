# Multi-threaded Number Processing

Operating Systems final project, Group 8.

This program takes a list of numbers, cuts it into equal parts, and gives each part to its own thread. Every thread adds up its numbers and counts the even ones. At the end the program adds the answers together and shows which thread did which part. It also runs the same job with 1 thread, so you can see how much faster the threads are.

It is written in Rust with the [egui](https://github.com/emilk/egui) window library, and it runs on Windows and Linux.

![The Workers tab](docs/screenshots/02-workers.png)

## Team

Sukhrob (group leader), Muso, Jasurbek, Muhammadmuso and Shohrukh.

The project report, with who did what, is in [docs/Group8_Report.docx](docs/Group8_Report.docx).

## Download

Go to the **Releases** page of this repository and download:

- **Windows:** `mt-number-processing-windows-x86_64.exe`. Double-click it.
- **Linux:** `mt-number-processing-linux-x86_64.tar.gz`. Unpack it, then run `./mt-number-processing`.

Nothing else needs to be installed.

## Build it yourself

You need [Rust](https://rustup.rs) 1.92 or newer.

- **Windows:** double-click `build.bat`. On Windows, Rust also needs the "Desktop development with C++" tools from Visual Studio Build Tools.
- **Linux:** run `./build.sh`. On Ubuntu or Debian you first need `sudo apt install build-essential`.

The finished program is put in the `dist` folder. To start it right after building, run `build.bat run` or `./build.sh run`.

To run the tests:

```sh
cargo test --release
```

## How to use it

The panel on the left has four steps. Then press **Run**.

1. **Numbers.** Choose where the list comes from:
   - **Random:** the program makes the list. Set how many numbers, the smallest and largest value, and a seed. The same seed always gives the same list.
   - **Type:** write or paste numbers yourself, separated by spaces, commas or new lines.
   - **File:** load a `.txt` or `.csv` file with numbers.
2. **Threads.** How many worker threads to use, from 2 to 32.
3. **What each thread does.** Each thread adds up its numbers and counts the even ones. Tick **Also count primes** to give every thread more work.
4. **Where threads save results.**
   - **Private:** each thread keeps its own result and the program adds them up at the end. This is the fastest way.
   - **Mutex:** all threads write into one shared result protected by a lock. They have to wait for each other, so it is very slow.
   - **Atomic:** all threads write into one shared result without a lock. It is still slow.

**Slow motion** makes every thread take about 4 seconds, so you can watch the progress bars fill. **Stop** cancels a run. **Compare 1 to 32 threads** runs the same list with 1, 2, 3, 4, 6, 8, 12, 16, 24 and 32 threads and draws a chart.

## What you see

| Tab | What it shows |
| --- | --- |
| **Workers** | The total sum, even and odd counts, the time with 1 thread and with your threads, how much faster it was, and whether the answer is correct. Below that, one row per thread: its name, thread ID, the CPU it ran on, which numbers it handled, its sum and its time. |
| **Timeline** | When each thread started and finished, next to a bar for the same job with 1 thread. |
| **Compare** | A chart of how much faster each thread count is than 1 thread. |
| **How it works** | The steps of a run in plain words. |

The **Log** at the bottom has one line from each thread when it starts and when it finishes.

| Timeline | Compare |
| --- | --- |
| ![Timeline](docs/screenshots/03-timeline.png) | ![Compare](docs/screenshots/04-benchmark.png) |

## What happens when you press Run

1. The window starts one helper thread, called the **coordinator**, so the window never freezes.
2. The coordinator makes the list once. All threads read this same list, so nothing is copied.
3. `split_evenly` cuts the list into equal parts, one per thread. If it does not divide evenly, the first parts get one extra number. For example, 10 numbers on 3 threads gives parts of 4, 3 and 3.
4. One thread is started for each part. They are named `worker-0`, `worker-1` and so on.
5. Each worker adds up its part and keeps the answer to itself.
6. The coordinator waits until every worker is finished (this is called **join**) and adds their answers together.
7. It runs the same job with 1 thread to check that the answer is the same and to measure how much faster the threads were.

All of the threading code is in [`src/engine.rs`](src/engine.rs).

| File | What is in it |
| --- | --- |
| `src/engine.rs` | Splitting the list, the worker threads, joining, adding up the answers, the speed test, unit tests |
| `src/os.rs` | Asks the operating system for the thread ID and the CPU a thread runs on |
| `src/input.rs` | The random number generator and the reader for typed or file input |
| `src/app.rs` | The window and the coordinator thread |
| `src/views.rs` | The four tabs |
| `src/kit.rs`, `src/theme.rs` | Buttons, charts, colours and fonts |

`--screenshots <folder>` runs a scripted demo and saves the screenshots used in this README.

## Fonts

IBM Plex Sans and IBM Plex Mono, under the SIL Open Font License ([assets/fonts/OFL-IBM-Plex.txt](assets/fonts/OFL-IBM-Plex.txt)).
