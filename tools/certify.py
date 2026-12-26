#!/usr/bin/env python3
"""Certificación del loop adversarial (fases 29-32) desde un clon limpio.

Complementa `cargo test --release` (tests/loop_certification.rs:
guesses exactos, splits sin contaminación, unicidad y validez) con lo
que un test de Rust no cubre bien:

1. Equivalencia réplica Python <-> flag de campeón: proto-f30/replica.py
   (campeón 30) y proto-f32/replica32.py cfg31() (campeón 31) dan los
   mismos guesses totales que --v30champ / --v31champ. Es el sustituto
   reproducible de los binarios congelados originales.
2. Tasa con tolerancia amplia: el defecto (fase 32) resuelve extreme
   por encima de un suelo muy conservador. La señal estable entre
   máquinas son los guesses exactos; la tasa solo detecta regresiones
   groseras, por eso el suelo es ~7x menor que lo medido al cerrar
   la fase 32 (222.200/s en la máquina de desarrollo).
3. Generadores: smoke de corpus/extreme_f29.py, extreme_f30.py,
   extreme_f31.py y extreme_f32.py con semilla fija y pocas
   evaluaciones; todo puzzle archivado debe tener solución única
   (--count) y solución registrada válida.

Uso (tras `cargo build --release`):
  python3 tools/certify.py [--solver target/release/yttem-sudoku]
Sale con código != 0 si algo falla. Sin datasets de terceros.
"""
import argparse, json, os, re, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FAILURES = []


def check(name, ok, detail=""):
    print(f"{'OK  ' if ok else 'FAIL'} {name}" + (f" — {detail}" if detail else ""))
    if not ok:
        FAILURES.append(name)


def split(name):
    path = os.path.join(ROOT, "corpus", "splits", name + ".txt")
    return [l.strip() for l in open(path) if len(l.strip()) == 81]


def run_solver(solver, flags, puzzles):
    r = subprocess.run([solver] + flags,
                       input=("\n".join(puzzles) + "\n").encode(),
                       capture_output=True)
    assert r.returncode == 0, r.stderr.decode()
    return r


def guesses(solver, flags, puzzles):
    r = run_solver(solver, flags, puzzles)
    return int(re.search(rb"guesses=(\d+)", r.stderr).group(1))


def valid_solution(puzzle, solution):
    if len(solution) != 81 or not solution.isdigit() or "0" in solution:
        return False
    if any(g.isdigit() and g != v for g, v in zip(puzzle, solution)):
        return False
    units = ([[r * 9 + c for c in range(9)] for r in range(9)]
             + [[r * 9 + c for r in range(9)] for c in range(9)]
             + [[(br + i // 3) * 9 + bc + i % 3 for i in range(9)]
                for br in (0, 3, 6) for bc in (0, 3, 6)])
    return all(sorted(solution[i] for i in u) == list("123456789")
               for u in units)


def replica_equivalence(solver):
    sys.path.insert(0, os.path.join(ROOT, "proto-f30"))
    from replica import Cfg, Solver
    cfg30 = lambda: Cfg(degw_eligible=1.0, bivw_eligible=2.0,
                        wcoef_eligible=5.0)
    for name in ("yttem-extreme-f30-train", "yttem-extreme-f30-holdout",
                 "yttem-extreme"):
        puzzles = split(name)
        replica = sum(Solver(cfg30()).solve(p)[1] for p in puzzles)
        binary = guesses(solver, ["--v30champ"], puzzles)
        check(f"réplica champ30 == --v30champ en {name}",
              replica == binary, f"{replica} vs {binary}")
    sys.path.insert(0, os.path.join(ROOT, "proto-f32"))
    from replica32 import Solver as Solver32, cfg31
    for name in ("yttem-extreme-f32-train", "yttem-extreme-f32-holdout",
                 "yttem-extreme"):
        puzzles = split(name)
        replica = sum(Solver32(cfg31()).solve(p)[1] for p in puzzles)
        binary = guesses(solver, ["--v31champ"], puzzles)
        check(f"réplica cfg31 == --v31champ en {name}",
              replica == binary, f"{replica} vs {binary}")


def rate_floor(solver):
    puzzles = split("yttem-extreme")
    repeat = 300
    t0 = time.time()
    r = run_solver(solver, ["-r", str(repeat)], puzzles)
    elapsed = time.time() - t0
    rate = len(puzzles) * repeat / elapsed
    g = int(re.search(rb"guesses=(\d+)", r.stderr).group(1))
    check("guesses defecto fase 32 en extreme exactos", g == 904 * repeat,
          f"{g} (esperado {904 * repeat})")
    check("tasa defecto en extreme sobre suelo amplio", rate > 30_000,
          f"{rate:,.0f}/s (suelo 30.000/s; cierre fase 32: 222.200/s)")


def generator_smoke(solver):
    smokes = [
        ("extreme_f29.py", ["--seed", "20261230", "--evals", "4000",
                            "--target", "3", "--min-guesses", "5"]),
        ("extreme_f30.py", ["--seed", "20261234", "--evals", "4000",
                            "--target", "3", "--min-guesses", "5"]),
        ("extreme_f31.py", ["--mode", "pure", "--seed", "20261239",
                            "--evals", "4000", "--target", "3",
                            "--min-guesses", "5"]),
        ("extreme_f32.py", ["--mode", "pure", "--seed", "20261245",
                            "--evals", "4000", "--target", "3",
                            "--min-guesses", "5"]),
    ]
    with tempfile.TemporaryDirectory() as tmp:
        for script, extra in smokes:
            out = os.path.join(tmp, script.replace(".py", ".jsonl"))
            r = subprocess.run(
                [sys.executable, os.path.join(ROOT, "corpus", script),
                 "--solver", solver, "--out", out] + extra,
                capture_output=True, text=True, timeout=600)
            if r.returncode != 0:
                check(f"smoke {script}", False,
                      r.stderr.strip().splitlines()[-1] if r.stderr else "")
                continue
            recs = [json.loads(l) for l in open(out)] if os.path.exists(out) else []
            ok = True
            for rec in recs:
                counted = run_solver(solver, ["--count"], [rec["puzzle"]])
                unique = b"solved=1" in counted.stderr
                ok = ok and unique and valid_solution(rec["puzzle"],
                                                      rec["solution"])
            check(f"smoke {script}: archivados únicos y válidos", ok,
                  f"{len(recs)} archivados")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--solver", default=os.path.join(
        ROOT, "target", "release", "yttem-sudoku"))
    ap.add_argument("--skip-generators", action="store_true",
                    help="omite el smoke de generadores (más rápido)")
    args = ap.parse_args()
    if not os.path.exists(args.solver):
        sys.exit(f"no existe {args.solver}: ejecuta antes "
                 "`cargo build --release`")
    replica_equivalence(args.solver)
    rate_floor(args.solver)
    if not args.skip_generators:
        generator_smoke(args.solver)
    if FAILURES:
        sys.exit(f"\n{len(FAILURES)} comprobaciones fallaron: {FAILURES}")
    print("\nCertificación completa: OK")


if __name__ == "__main__":
    main()
