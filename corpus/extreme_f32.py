#!/usr/bin/env python3
"""Fase 32: adversarios frescos contra el campeon fase 31.

Recocido sobre pistas preservando la solucion (mutaciones solo anaden
pistas de la solucion o retiran pistas), unicidad verificada con
--count (tope 2) del solver del repo (target/release/yttem-sudoku;
--count/--print no dependen del campeon) en cada candidato plausible.
Objetivo = guesses del campeon fase 31 via replica Python exacta
(proto-f32/replica32.py, incluida en el repo, configuracion cfg31();
verificada guess a guess contra el solver del repo con --v31champ:
totales 1572/1551/957 en f32-train/f32-holdout/extreme, identicos).

Modos:
  pure:     objetivo = guesses del campeon 31; archiva >= min_guesses.
  mid:      objetivo = guesses + 10 si la raiz cae en el sub-regimen
            medio del regimen elegible de la fase 31 (ne2>=3 y
            51<=nu<=56); archiva >= min_guesses en cualquier zona o
            >=13 en la zona mid.
  sub:      objetivo = guesses + 10 si la raiz cae en el sub-regimen
            bajo (ne2>=3 y nu<=50); archiva >= min_guesses en
            cualquier zona o >=13 en la zona sub.
  boundary: objetivo = guesses + 10 fuera del regimen elegible pero
            cerca de el (ne2<=2 y nu<=58, o ne2>=3 y 57<=nu<=62);
            archiva >= min_guesses o >=13 en esa zona.
Los modos mid/sub/boundary buscan tableros donde el orden de valores
y los coeficientes del campeon 31 (fail-first sub, orden inverso mid)
puedan invertirse en contra.

Semillas: solo splits de entrenamiento (f31/f30/f29/f29new train),
nunca holdout; con --uniform, semillas uniformes de --seed-file.
Archivo con diversidad: distancia de pistas >= 4 frente a archivados
y frente a todo el corpus existente (extreme, dual, f29/f29new/f30/f31
train+holdout, hard, top375 y salidas f32 previas), tope por solucion
origen (--cap-solution).

Uso (desde un clon limpio, tras `cargo build --release`):
  python3 corpus/extreme_f32.py --mode pure --seed 20261245 \
       --out extreme_f32.jsonl
"""
import argparse, json, math, os, random, re, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "proto-f32"))
from replica32 import Cfg, Solver, cfg31  # noqa: E402

S_RE = re.compile(rb"solved=(\d+)")


def cfg_champ31():
    return cfg31()


def evaluate(puzzle):
    """Guesses campeon 31 + stats de raiz (ne2, nu, elegible)."""
    cfg = cfg_champ31()
    sol, g = Solver(cfg).solve(puzzle)
    assert sol is not None
    rs = cfg.root_stats
    return g, rs.get("ne2", -1), rs.get("nu", -1), bool(rs.get("cand29"))


def boundary_zone(ne2, nu):
    # fuera del elegible del campeon 31 (ne2>=3, nu<=56) pero cerca
    return (ne2 <= 2 and nu <= 58) or (ne2 >= 3 and 57 <= nu <= 62)

def zone_of(mode, ne2, nu):
    if mode == "mid":
        return ne2 >= 3 and 51 <= nu <= 56
    if mode == "sub":
        return ne2 >= 3 and nu <= 50
    if mode == "boundary":
        return boundary_zone(ne2, nu)
    return False


def to_str(grid):
    return "".join(str(v) if v else "." for v in grid)


def clue_dist(a, b):
    return sum(1 for x, y in zip(a, b) if (x == ".") != (y == "."))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--solver", default=os.path.join(HERE, "..", "target", "release", "yttem-sudoku"))
    ap.add_argument("--mode", choices=("pure", "boundary", "mid", "sub"), default="pure")
    ap.add_argument("--seed", type=int, default=20261239)
    ap.add_argument("--evals", type=int, default=200000)
    ap.add_argument("--target", type=int, default=140)
    ap.add_argument("--min-guesses", type=int, default=20)
    ap.add_argument("--out", default=os.path.join(HERE, "extreme_f32.jsonl"))
    ap.add_argument("--seed-file", action="append", default=[])
    ap.add_argument("--cap-solution", type=int, default=4)
    ap.add_argument("--min-distance", type=int, default=4)
    ap.add_argument("--uniform", action="store_true",
                    help="semillas uniformes (diversidad de soluciones)")
    args = ap.parse_args()
    rng = random.Random(args.seed)
    t0 = time.time()

    existing = []
    for name in ("yttem-extreme.txt", "yttem-extreme-dual.txt",
                 "yttem-extreme-f29-train.txt", "yttem-extreme-f29-holdout.txt",
                 "yttem-extreme-f29new-train.txt",
                 "yttem-extreme-f29new-holdout.txt",
                 "yttem-extreme-f30-train.txt",
                 "yttem-extreme-f30-holdout.txt",
                 "yttem-extreme-f31-train.txt",
                 "yttem-extreme-f31-holdout.txt",
                 "yttem-hard.txt", "yttem-top375.txt"):
        existing += [l.strip() for l in open(os.path.join(HERE, "splits", name))
                     if len(l.strip()) == 81]
    for prev in ("extreme_f32.jsonl", "extreme_f32b.jsonl", "extreme_f32c.jsonl", "extreme_f32d.jsonl", "extreme_f31_all.jsonl"):
        pp = os.path.join(HERE, prev)
        if os.path.exists(pp) and os.path.abspath(args.out) != os.path.abspath(pp):
            existing += [json.loads(l)["puzzle"] for l in open(pp)]
    existing = list(dict.fromkeys(existing))
    print(f"existentes para distancia: {len(existing)}", flush=True)
    # Mascara de pistas de existentes para distancia rapida.
    exist_masks = []
    for p in existing:
        m = 0
        for i, ch in enumerate(p):
            if ch.isdigit():
                m |= 1 << i
        exist_masks.append(m)

    seed_files = args.seed_file or [
        os.path.join(HERE, "splits", "yttem-extreme-f31-train.txt"),
        os.path.join(HERE, "splits", "yttem-extreme-f30-train.txt"),
        os.path.join(HERE, "splits", "yttem-extreme-f29-train.txt"),
        os.path.join(HERE, "splits", "yttem-extreme-f29new-train.txt"),
    ]
    puzzles = []
    for sf in seed_files:
        puzzles += [l.strip() for l in open(sf) if len(l.strip()) == 81]
    puzzles = list(dict.fromkeys(puzzles))
    r = subprocess.run([args.solver, "--print"],
                       input="\n".join(puzzles) + "\n",
                       capture_output=True, text=True)
    sols = [l.strip() for l in r.stdout.splitlines() if len(l.strip()) == 81]
    assert len(sols) == len(puzzles), (len(sols), len(puzzles))
    seeds = []
    for p, sol in zip(puzzles, sols):
        g, ne2, nu, elig = evaluate(p)
        seeds.append({"puzzle": p, "solution": sol, "guesses": g,
                      "ne2": ne2, "nu": nu, "eligible": elig})
    # Cadenas sembradas con probabilidad proporcional a guesses+2:
    # los tableros semilla duros son mejor punto de partida.
    weights = [1] * len(seeds) if args.uniform else [s["guesses"] + 2 for s in seeds]
    print(f"semillas de entrenamiento: {len(seeds)} "
          f"guesses media {sum(s['guesses'] for s in seeds)/len(seeds):.1f} "
          f"max {max(s['guesses'] for s in seeds)}", flush=True)

    archive = {}
    archive_masks = []
    per_solution = {}
    seen = set()
    evals = 0
    chain_idx = 0
    stats = {"count_checks": 0, "unique": 0, "max_unique_g": 0,
             "unique_ge14": 0, "unique_ge20": 0, "unique_ge25": 0,
             "unique_ge30": 0, "unique_boundary_ge14": 0,
             "unique_eligible_ge20": 0, "reject_cap": 0,
             "reject_distance": 0, "record_calls": 0}

    def score(g, ne2, nu):
        if zone_of(args.mode, ne2, nu):
            return g + 10
        return g

    def archivable(g, ne2, nu):
        if g >= args.min_guesses:
            return True
        return args.mode != "pure" and g >= 13 and zone_of(args.mode, ne2, nu)

    def record(puzzle, g, ne2, nu, elig, sol):
        if not archivable(g, ne2, nu) or puzzle in archive:
            return
        stats["record_calls"] += 1
        if per_solution.get(sol, 0) >= args.cap_solution:
            stats["reject_cap"] += 1
            return
        mask = 0
        for i, ch in enumerate(puzzle):
            if ch.isdigit():
                mask |= 1 << i
        for m in archive_masks + exist_masks:
            if (mask ^ m).bit_count() < args.min_distance:
                stats["reject_distance"] += 1
                return
        archive[puzzle] = {"puzzle": puzzle, "solution": sol,
                           "guesses_champ31": g, "root_ne2": ne2,
                           "root_nu": nu, "root_eligible": elig,
                           "boundary_zone": boundary_zone(ne2, nu), "root_regime": ("sub" if ne2>=3 and nu<=50 else "mid" if ne2>=3 and nu<=56 else "out"),
                           "clues": mask.bit_count(), "mode": args.mode,
                           "seed": args.seed}
        archive_masks.append(mask)
        per_solution[sol] = per_solution.get(sol, 0) + 1

    def unique(puzzle):
        stats["count_checks"] += 1
        r = subprocess.run([args.solver, "--count"],
                           input=(puzzle + "\n").encode(), capture_output=True)
        return int(S_RE.search(r.stderr).group(1)) == 1

    while evals < args.evals and len(archive) < args.target:
        seed_row = rng.choices(seeds, weights=weights)[0]
        chain_idx += 1
        sol = [int(c) for c in seed_row["solution"]]
        grid = [int(c) if c.isdigit() else 0 for c in seed_row["puzzle"]]
        # Modo boundary: sin perturbacion inicial (quitar pistas rompe
        # la unicidad y la cadena no puede moverse); la frontera se
        # busca con el bonus de objetivo y mas movimientos de retirada.
        cur = to_str(grid)
        cur_g, cur_ne2, cur_nu, _ = evaluate(cur)
        cur_s = score(cur_g, cur_ne2, cur_nu)
        best, best_s, best_grid = cur, cur_s, grid[:]
        steps = 2500
        for step in range(steps):
            if evals >= args.evals or len(archive) >= args.target:
                break
            temp = 3.0 * (0.15 / 3.0) ** (step / steps)
            clues = [i for i, v in enumerate(grid) if v]
            empties = [i for i, v in enumerate(grid) if not v]
            g2 = grid[:]
            move = rng.random()
            p_swap, p_remove, p_add2 = ((0.40, 0.65, 0.90)
                                        if args.mode in ("boundary", "mid")
                                        else (0.55, 0.70, 0.90))
            if move < p_swap:
                g2[rng.choice(clues)] = 0
                j = rng.choice(empties); g2[j] = sol[j]
            elif move < p_remove:
                g2[rng.choice(clues)] = 0
            elif move < p_add2:
                j = rng.choice(empties); g2[j] = sol[j]
                for i in rng.sample(clues, 2):
                    g2[i] = 0
            else:
                k = rng.randint(2, 5)
                for j in rng.sample(empties, k):
                    g2[j] = sol[j]
                clues2 = [i for i, v in enumerate(g2) if v]
                for i in rng.sample(clues2, min(len(clues2), k + rng.randint(0, 2))):
                    g2[i] = 0
            cand = to_str(g2)
            if cand in seen:
                continue
            seen.add(cand)
            evals += 1
            g, ne2, nu, elig = evaluate(cand)
            s = score(g, ne2, nu)
            if g < max(4, cur_g - 8) and g < 12 and not (
                    zone_of(args.mode, ne2, nu) and g >= 6):
                continue
            if not unique(cand):
                continue
            stats["unique"] += 1
            stats["max_unique_g"] = max(stats["max_unique_g"], g)
            for th in (14, 20, 25, 30):
                if g >= th:
                    stats[f"unique_ge{th}"] += 1
            if g >= 14 and boundary_zone(ne2, nu):
                stats["unique_boundary_ge14"] += 1
            if g >= 20 and elig:
                stats["unique_eligible_ge20"] += 1
            record(cand, g, ne2, nu, elig, seed_row["solution"])
            delta = s - cur_s
            if delta >= 0 or rng.random() < math.exp(delta / max(temp, 0.05)):
                grid, cur, cur_g, cur_s = g2, cand, g, s
                if s > best_s:
                    best, best_s, best_grid = cand, s, g2[:]
            if step % 700 == 699 and cur_s < best_s - 6:
                grid, cur, cur_s = best_grid[:], best, best_s
        print(f"cadena {chain_idx} best_score={best_s} "
              f"archivo={len(archive)} evals={evals} "
              f"t={time.time()-t0:.0f}s", flush=True)

    recs = sorted(archive.values(), key=lambda r: -r["guesses_champ31"])
    with open(args.out, "w") as f:
        for r in recs:
            f.write(json.dumps(r) + "\n")
    gs = [r["guesses_champ31"] for r in recs]
    summary = {"seed": args.seed, "mode": args.mode, "evals": evals,
               "archived": len(recs), "min_guesses": args.min_guesses,
               "guesses_mean": sum(gs) / max(len(gs), 1),
               "guesses_min": min(gs) if gs else 0,
               "guesses_max": max(gs) if gs else 0,
               "boundary_archived": sum(r["boundary_zone"] for r in recs),
               "eligible_archived": sum(r["root_eligible"] for r in recs),
               "stats": stats, "seconds": time.time() - t0}
    with open(args.out.replace(".jsonl", "_summary.json"), "w") as f:
        json.dump(summary, f, indent=1)
    print(json.dumps(summary, indent=1))


if __name__ == "__main__":
    main()
