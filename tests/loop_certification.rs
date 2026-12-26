//! Certificación del loop adversarial (fases 29-32) sin datasets de
//! terceros: solo corpus propios incluidos en el repo.
//!
//! Qué certifica:
//! 1. Guesses exactos de los campeones 28-32 en los corpus propios
//!    (la señal estable entre máquinas; la tasa depende del hardware
//!    y se comprueba con tolerancia amplia en `tools/certify.py`).
//! 2. Splits de reserva sin contaminación: train/holdout disjuntos y
//!    sin solape con los corpus anteriores a su fase, por hash de
//!    puzzle. (Excepciones documentadas: f29 train+holdout particiona
//!    `yttem-extreme`, `yttem-extreme-dual` es subconjunto suyo y
//!    `yttem-top375` solapa extreme/hard por construcción.)
//! 3. Reproducibilidad fase 32: guesses exactos del defecto en
//!    extreme/dual/holdout f32 y soluciones válidas (givens + 27
//!    unidades) en extreme y holdout f32.
//! 4. Unicidad: `--count` confirma solución única en extreme, dual y
//!    holdouts f29-f32 completos.
//!
//! La generación de puzzles únicos con semilla fija y la equivalencia
//! réplica Python <-> flag de campeón las certifica
//! `tools/certify.py` (también en CI).
use std::collections::HashSet;
use std::io::Write;
use std::process::{Command, Stdio};

fn split(name: &str) -> Vec<String> {
    let path = format!("{}/corpus/splits/{name}.txt", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("leer {path}: {e}"))
        .lines()
        .map(str::trim)
        .filter(|l| l.len() == 81)
        .map(str::to_owned)
        .collect()
}

fn run(args: &[&str], puzzles: &[String]) -> (String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_yttem-sudoku"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn solver");
    let input = puzzles.join("\n") + "\n";
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(input.as_bytes())
        .expect("escribir puzzles");
    let out = child.wait_with_output().expect("wait solver");
    assert!(out.status.success(), "solver falló: {:?}", out.status);
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn guesses(args: &[&str], puzzles: &[String]) -> u64 {
    let (_, stderr) = run(args, puzzles);
    stderr
        .split_whitespace()
        .find_map(|tok| tok.strip_prefix("guesses="))
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("sin guesses= en stderr: {stderr}"))
}

/// (dataset, [guesses champ28, 29, 30, 31, 32-defecto])
const EXPECTED: &[(&str, [u64; 5])] = &[
    ("yttem-extreme", [5408, 2854, 1169, 957, 904]),
    ("yttem-extreme-dual", [1513, 1041, 477, 476, 478]),
    ("yttem-extreme-f29-train", [2749, 1438, 582, 477, 456]),
    ("yttem-extreme-f29-holdout", [2659, 1416, 587, 480, 448]),
    ("yttem-extreme-f29new-train", [928, 568, 232, 112, 112]),
    ("yttem-extreme-f29new-holdout", [1136, 506, 228, 159, 145]),
    ("yttem-extreme-f30-train", [2246, 3409, 853, 579, 535]),
    ("yttem-extreme-f30-holdout", [2431, 3435, 945, 640, 571]),
    ("yttem-extreme-f31-train", [813, 939, 1249, 617, 557]),
    ("yttem-extreme-f31-holdout", [661, 856, 1246, 598, 604]),
    ("yttem-extreme-f32-train", [817, 838, 1050, 1572, 1005]),
    ("yttem-extreme-f32-holdout", [947, 950, 1118, 1551, 1069]),
    ("yttem-top375", [7262, 4422, 2514, 2083, 2068]),
    ("yttem-hard", [3031, 2725, 2384, 2202, 2237]),
];

const CHAMPS: [&[&str]; 5] = [
    &["--v28champ"],
    &["--v29champ"],
    &["--v30champ"],
    &["--v31champ"],
    &[],
];

#[test]
fn champions_exact_guesses_on_own_corpora() {
    for (name, expected) in EXPECTED {
        let puzzles = split(name);
        for (i, flags) in CHAMPS.iter().enumerate() {
            assert_eq!(
                guesses(flags, &puzzles),
                expected[i],
                "campeón {} en {name}",
                28 + i
            );
        }
    }
}

#[test]
fn holdout_splits_uncontaminated() {
    let set = |name: &str| -> HashSet<String> { split(name).into_iter().collect() };
    // f29 train+holdout particiona extreme; dual es subconjunto.
    let extreme = set("yttem-extreme");
    let f29_train = set("yttem-extreme-f29-train");
    let f29_holdout = set("yttem-extreme-f29-holdout");
    assert!(f29_train.is_disjoint(&f29_holdout));
    assert_eq!(&f29_train | &f29_holdout, extreme);
    assert!(set("yttem-extreme-dual").is_subset(&extreme));
    // Cada fase posterior: train/holdout disjuntos entre sí y sin
    // solape con todo lo anterior (extreme, dual, fases previas).
    let mut previous = extreme.clone();
    previous.extend(set("yttem-extreme-dual"));
    for phase in ["f29new", "f30", "f31", "f32"] {
        let train = set(&format!("yttem-extreme-{phase}-train"));
        let holdout = set(&format!("yttem-extreme-{phase}-holdout"));
        assert!(train.is_disjoint(&holdout), "{phase} train/holdout solapan");
        assert!(
            train.is_disjoint(&previous) && holdout.is_disjoint(&previous),
            "{phase} contamina corpus anteriores"
        );
        previous.extend(train);
        previous.extend(holdout);
    }
    // Sin duplicados internos en ningún split certificado.
    for (name, _) in EXPECTED {
        let puzzles = split(name);
        let unique: HashSet<&String> = puzzles.iter().collect();
        assert_eq!(unique.len(), puzzles.len(), "duplicados en {name}");
    }
}

fn valid_solution(puzzle: &str, solution: &str) -> bool {
    let p: Vec<u8> = puzzle.bytes().collect();
    let s: Vec<u8> = solution.bytes().collect();
    if s.len() != 81 || !s.iter().all(|b| (b'1'..=b'9').contains(b)) {
        return false;
    }
    if p.iter().zip(&s).any(|(g, v)| g.is_ascii_digit() && g != v) {
        return false;
    }
    let unit_ok = |cells: &[usize]| {
        let mut seen = [false; 10];
        cells.iter().all(|&i| {
            let d = (s[i] - b'0') as usize;
            !seen[d] && {
                seen[d] = true;
                true
            }
        })
    };
    (0..9).all(|r| unit_ok(&(0..9).map(|c| r * 9 + c).collect::<Vec<_>>()))
        && (0..9).all(|c| unit_ok(&(0..9).map(|r| r * 9 + c).collect::<Vec<_>>()))
        && (0..9).all(|b| {
            let (br, bc) = (b / 3 * 3, b % 3 * 3);
            unit_ok(
                &(0..9)
                    .map(|i| (br + i / 3) * 9 + bc + i % 3)
                    .collect::<Vec<_>>(),
            )
        })
}

#[test]
fn phase32_default_reproducible_and_valid() {
    for name in ["yttem-extreme", "yttem-extreme-f32-holdout"] {
        let puzzles = split(name);
        let (stdout, _) = run(&["--print"], &puzzles);
        let solutions: Vec<&str> = stdout.lines().collect();
        assert_eq!(solutions.len(), puzzles.len(), "{name}: nº soluciones");
        for (p, s) in puzzles.iter().zip(&solutions) {
            assert!(valid_solution(p, s), "{name}: solución inválida {p} -> {s}");
        }
    }
    // Guesses exactos del defecto ya cubiertos en la tabla; aquí la
    // unicidad completa de los corpus del loop.
    for name in [
        "yttem-extreme",
        "yttem-extreme-dual",
        "yttem-extreme-f29-holdout",
        "yttem-extreme-f30-holdout",
        "yttem-extreme-f31-holdout",
        "yttem-extreme-f32-holdout",
    ] {
        let puzzles = split(name);
        let (_, stderr) = run(&["--count"], &puzzles);
        assert!(
            stderr.contains(&format!("solved={}", puzzles.len())),
            "{name}: no todos únicos: {stderr}"
        );
    }
}
