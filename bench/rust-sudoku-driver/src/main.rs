// Black-box benchmark driver for the Emerentius/sudoku library,
// using only its documented public API (readme example).
// Reads 81-char puzzle lines from stdin, parses once, then solves
// --repeat times and emits the summary format bench.py expects.
// --print prints one solution per line instead of timing repeats.
use std::io::Read;
use std::time::Instant;
use sudoku::Sudoku;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut repeat: usize = 1;
    let mut print = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--repeat" => {
                match args.get(i + 1).and_then(|v| v.parse().ok()) {
                    Some(v) if v >= 1 => repeat = v,
                    _ => {
                        eprintln!("error: --repeat necesita un entero >= 1");
                        std::process::exit(2);
                    }
                }
                i += 2;
            }
            "--print" => {
                print = true;
                i += 1;
            }
            other => {
                eprintln!("error: flag desconocido {other}");
                std::process::exit(2);
            }
        }
    }
    let mut input = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut input) {
        eprintln!("error: leyendo stdin: {e}");
        std::process::exit(1);
    }
    let puzzles: Vec<Sudoku> = input
        .lines()
        .map(str::trim)
        .filter(|l| l.len() == 81)
        .filter_map(|l| Sudoku::from_str_line(l).ok())
        .collect();

    if print {
        for p in &puzzles {
            match p.solution() {
                Some(s) => println!("{s}"),
                None => println!("{:81}", ""),
            }
        }
        return;
    }

    let t0 = Instant::now();
    let mut solved: usize = 0;
    let mut checksum: u64 = 0;
    for _ in 0..repeat {
        for p in &puzzles {
            if let Some(s) = p.solution() {
                solved += 1;
                checksum = checksum.wrapping_add(s.to_bytes()[0] as u64);
            }
        }
    }
    let secs = t0.elapsed().as_secs_f64();
    let total = puzzles.len() * repeat;
    eprintln!(
        "puzzles={total} solved={solved} guesses=-1 time={secs:.3}s rate={:.1}/s checksum={checksum}",
        total as f64 / secs
    );
}
