//! Tests de humo de la CLI: solución conocida, contradictorio,
//! insatisfacible, conteo de unicidad, entrada malformada y flags.
use std::io::Write;
use std::process::{Command, Stdio};

const PUZZLE: &str =
    "530070000600195000098000060800060003400803001700020006060000280000419005000080079";
const SOLUTION: &str =
    "534678912672195348198342567859761423426853791713924856961537284287419635345286179";

fn run(args: &[&str], input: &str) -> (bool, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_yttem-sudoku"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn solver");
    // El solver puede salir antes de leer stdin (flags invalidos):
    // un broken pipe aqui no es fallo del test.
    let _ = child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(input.as_bytes());
    let out = child.wait_with_output().expect("wait solver");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn known_puzzle_solution() {
    let (ok, stdout, stderr) = run(&["--print"], &format!("{PUZZLE}\n"));
    assert!(ok, "stderr: {stderr}");
    assert_eq!(stdout.trim(), SOLUTION);
    assert!(stderr.contains("solved=1"), "stderr: {stderr}");
}

#[test]
fn contradictory_givens_not_solved() {
    let input = format!("11{}\n", "0".repeat(79));
    let (ok, stdout, stderr) = run(&["--print"], &input);
    assert!(ok, "stderr: {stderr}");
    assert!(stdout.trim().is_empty());
    assert!(stderr.contains("solved=0"), "stderr: {stderr}");
}

#[test]
fn unsatisfiable_not_solved() {
    // Givens válidos sin solución: la primera fila pide un 9 en la
    // última celda, pero la columna ya tiene un 9.
    let input = format!("123456780000000009{}\n", "0".repeat(63));
    let (ok, stdout, stderr) = run(&["--print"], &input);
    assert!(ok, "stderr: {stderr}");
    assert!(stdout.trim().is_empty());
    assert!(stderr.contains("solved=0"), "stderr: {stderr}");
}

#[test]
fn empty_grid_solves_and_count_rejects_multiple() {
    let empty = format!("{}\n", "0".repeat(81));
    let (ok, stdout, _) = run(&["--print"], &empty);
    assert!(ok);
    assert_eq!(stdout.trim().len(), 81);
    // --count solo cuenta puzzles de solución única.
    let (ok, _, stderr) = run(&["--count"], &empty);
    assert!(ok);
    assert!(stderr.contains("solved=0"), "stderr: {stderr}");
    let (ok, _, stderr) = run(&["--count"], &format!("{PUZZLE}\n"));
    assert!(ok);
    assert!(stderr.contains("solved=1"), "stderr: {stderr}");
}

#[test]
fn malformed_input_is_reported_not_solved() {
    for input in ["123\n", ""] {
        let (ok, stdout, stderr) = run(&["--print"], input);
        assert!(ok, "input {input:?} stderr: {stderr}");
        assert!(stdout.trim().is_empty(), "input {input:?}");
        assert!(!stderr.contains("NaN") && !stderr.contains("inf"),
            "input {input:?} stderr: {stderr}");
    }
}

#[test]
fn parallel_print_keeps_input_order() {
    let input = format!("{PUZZLE}\n").repeat(100);
    let (ok, stdout, stderr) = run(&["-j", "4", "--print"], &input);
    assert!(ok, "stderr: {stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 100);
    assert!(lines.iter().all(|l| *l == SOLUTION));
}

#[test]
fn bad_flags_fail_with_usage() {
    for args in [&["--nonsense"][..], &["-r", "0"][..], &["-j", "abc"][..]] {
        let (ok, _, stderr) = run(args, &format!("{PUZZLE}\n"));
        assert!(!ok, "args {args:?} should fail");
        assert!(stderr.contains("Uso") || stderr.contains("error"),
            "args {args:?} stderr: {stderr}");
    }
    let (ok, stdout, _) = run(&["--help"], "");
    assert!(ok);
    assert!(stdout.contains("Uso"), "stdout: {stdout}");
}

#[test]
fn tuning_flags_cannot_crash_champion() {
    // Auditoria H1/H2: bump <= 0 o coef 0 con bump enorme producia
    // pesos inf/NaN, seleccion con cell=usize::MAX y UB/panic.
    for args in [
        &["--v14bump", "0"][..],
        &["--v14bump", "-1000"][..],
        &["--v14wcoef", "0", "--v14bump", "100001"][..],
        &["--v14wcoef", "-5"][..],
    ] {
        let (ok, _, stderr) = run(args, &format!("{PUZZLE}\n"));
        assert!(!ok, "args {args:?} should be rejected");
        assert!(stderr.contains("error"), "args {args:?} stderr: {stderr}");
    }
}

#[test]
fn parallel_does_not_ignore_legacy_modes() {
    // Auditoria H4: con -j y >=64 puzzles, --count se ignoraba y se
    // resolvia con otro solver. Ahora: secuencial con aviso y el
    // conteo de unicidad se respeta.
    let input = format!("{PUZZLE}\n").repeat(100);
    let (ok, _, stderr) = run(&["--count", "-j", "4"], &input);
    assert!(ok, "stderr: {stderr}");
    assert!(stderr.contains("solved=100"), "stderr: {stderr}");
    assert!(stderr.contains("secuencial"), "stderr: {stderr}");
}

#[test]
fn fase19_bank_and_champion_reproducible() {
    // Fase 19: sin nuevo campeon; --v18champ reproduce el defecto y
    // el banco --v19 (modo 0 y una config e3+vord) resuelve igual.
    for args in [
        &["--print"][..],
        &["--print", "--v18champ"][..],
        &["--print", "--v19", "0"][..],
        &["--print", "--v19", "0", "--v19vord", "1", "--v19e2", "8",
          "--v19dmin", "2"][..],
    ] {
        let (ok, stdout, stderr) = run(args, &format!("{PUZZLE}\n"));
        assert!(ok, "args {args:?} stderr: {stderr}");
        assert_eq!(stdout.trim(), SOLUTION, "args {args:?}");
    }
}

#[test]
fn fase19_tuning_flags_are_validated() {
    // Los flags nuevos de la fase 19 entran en la validacion estricta:
    // desconocidos o valores fuera de rango se rechazan (exit != 0),
    // no se ignoran ni llegan a la seleccion como inf/NaN.
    for args in [
        &["--v19deg"][..],
        &["--v19coef", "0"][..],
        &["--v19bump", "0"][..],
        &["--v19bump", "100000"][..],
        &["--v19e2", "-1"][..],
        &["--v19nonsense", "1"][..],
    ] {
        let (ok, _, stderr) = run(args, &format!("{PUZZLE}\n"));
        assert!(!ok, "args {args:?} should be rejected");
        assert!(stderr.contains("error"), "args {args:?} stderr: {stderr}");
    }
}

#[test]
fn fase32_champions_batch_spec_and_validation() {
    // Fase 32: defecto y campeones 28-31 resuelven igual; --batch y
    // --spec (opt-in) imprimen la misma solucion; flags nuevos
    // validados en estricto.
    for args in [
        &["--print"][..],
        &["--print", "--v31champ"][..],
        &["--print", "--v30champ"][..],
        &["--print", "--v29champ"][..],
        &["--print", "--v28champ"][..],
        &["--print", "--batch"][..],
        &["--print", "--spec", "4"][..],
        &["--print", "--spec", "0"][..],
    ] {
        let (ok, stdout, stderr) = run(args, &format!("{PUZZLE}\n"));
        assert!(ok, "args {args:?} stderr: {stderr}");
        assert_eq!(stdout.trim(), SOLUTION, "args {args:?}");
    }
    for args in [
        &["--v32altdeg", "999999"][..],
        &["--v32nonsense", "1"][..],
        &["--spec", "abc"][..],
        &["--v20bump", "0"][..],
    ] {
        let (ok, _, stderr) = run(args, &format!("{PUZZLE}\n"));
        assert!(!ok, "args {args:?} should be rejected");
        assert!(stderr.contains("error"), "args {args:?} stderr: {stderr}");
    }
}
