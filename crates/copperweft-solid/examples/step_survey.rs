//! Reads STEP files with the reader the 3D preview uses, to see how it does
//! on models it was not written against.
//!
//! ```text
//! cargo run --release -p copperweft-solid --example step_survey -- survey <directory> [every Nth]
//! cargo run --release -p copperweft-solid --example step_survey -- show <file.step> <out.ppm> [yaw pitch]
//! ```
//!
//! `survey` reads every `.step` / `.stp` under the directory and says how
//! many could be read, which could not, which took longest, and which came
//! out with a size no electronic part has. `show` draws one model.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use copperweft_solid::{Camera, Model, render, step};

fn files_under(directory: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_under(&path, out);
        } else if path
            .extension()
            .and_then(|end| end.to_str())
            .is_some_and(|end| matches!(end.to_ascii_lowercase().as_str(), "step" | "stp"))
        {
            out.push(path);
        }
    }
}

struct Outcome {
    path: PathBuf,
    took: Duration,
    read: Result<Model, String>,
}

fn read(path: &Path) -> Outcome {
    let started = Instant::now();
    let read = std::fs::read(path)
        .map_err(|why| why.to_string())
        .and_then(|bytes| {
            step::read(&String::from_utf8_lossy(&bytes)).map_err(|why| why.to_string())
        });
    Outcome {
        path: path.to_owned(),
        took: started.elapsed(),
        read,
    }
}

fn survey(directory: &Path, every: usize) {
    let mut files = Vec::new();
    files_under(directory, &mut files);
    files.sort();
    let files: Vec<PathBuf> = files.into_iter().step_by(every.max(1)).collect();
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let started = Instant::now();
    let mut outcomes: Vec<Outcome> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(path) = files.get(index) else {
                            return mine;
                        };
                        mine.push(read(path));
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap_or_default())
            .collect()
    });
    outcomes.sort_by(|a, b| a.path.cmp(&b.path));

    let mut triangles = 0;
    let mut failed = Vec::new();
    let mut odd = Vec::new();
    for outcome in &outcomes {
        match &outcome.read {
            Ok(model) => {
                triangles += model.triangles.len();
                let (min, max) = model.bounds().unwrap_or(([0.0; 3], [0.0; 3]));
                let size = (0..3).map(|axis| max[axis] - min[axis]).fold(0.0, f64::max);
                let finite = min.iter().chain(&max).all(|part| part.is_finite());
                if !finite || !(0.05..=400.0).contains(&size) {
                    odd.push(format!("{}: {size:.3} mm across", outcome.path.display()));
                }
            }
            Err(why) => failed.push(format!("{}: {why}", outcome.path.display())),
        }
    }
    println!(
        "{} files in {:.1} s: {} read, {} not, {} triangles",
        outcomes.len(),
        started.elapsed().as_secs_f64(),
        outcomes.len() - failed.len(),
        failed.len(),
        triangles
    );
    for line in failed.iter().take(40) {
        println!("  not read: {line}");
    }
    for line in odd.iter().take(40) {
        println!("  odd size: {line}");
    }
    outcomes.sort_by_key(|outcome| core::cmp::Reverse(outcome.took));
    for outcome in outcomes.iter().take(8) {
        println!(
            "  slow: {:.2} s, {} triangles: {}",
            outcome.took.as_secs_f64(),
            outcome
                .read
                .as_ref()
                .map_or(0, |model| model.triangles.len()),
            outcome.path.display()
        );
    }
}

fn show(file: &Path, out: &Path, yaw: f64, pitch: f64) -> Result<(), String> {
    let outcome = read(file);
    let model = outcome.read?;
    let (width, height) = (900, 700);
    let camera = Camera::fitting(&model, yaw, pitch, width, height);
    let image = render(&model, &camera, width, height, 2, [0x26, 0x2c, 0x36]);
    let mut bytes = format!("P6\n{} {}\n255\n", image.width, image.height).into_bytes();
    for pixel in image.rgba.as_chunks::<4>().0 {
        bytes.extend_from_slice(&pixel[..3]);
    }
    std::fs::write(out, bytes).map_err(|why| why.to_string())?;
    println!(
        "{} triangles in {:.3} s, bounds {:?}",
        model.triangles.len(),
        outcome.took.as_secs_f64(),
        model.bounds()
    );
    Ok(())
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let number = |index: usize, otherwise: f64| {
        words
            .get(index)
            .and_then(|word| word.parse().ok())
            .unwrap_or(otherwise)
    };
    match words.as_slice() {
        ["survey", directory, rest @ ..] => {
            let every = rest.first().and_then(|word| word.parse().ok()).unwrap_or(1);
            survey(Path::new(directory), every);
        }
        ["show", file, out, ..] => {
            if let Err(why) = show(
                Path::new(file),
                Path::new(out),
                number(3, -0.6),
                number(4, 0.6),
            ) {
                eprintln!("{why}");
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!("survey <directory> [every Nth] | show <file.step> <out.ppm> [yaw pitch]");
            std::process::exit(2);
        }
    }
}
