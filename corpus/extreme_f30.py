#!/usr/bin/env python3
"""Fase 30: adversarios frescos contra el campeon fase 29 (congelado).

Recocido sobre pistas preservando la solucion (mutaciones solo anaden
pistas de la solucion o retiran pistas), unicidad verificada con
--count (tope 2) en cada candidato plausible, objetivo = guesses
del campeon fase 29, evaluado con el solver del repo y el flag
--v29champ (equivalente al binario congelado original proto-f30/champ29:
3409 guesses en f30-train y 2854 en extreme, identicos).
Semillas: splits de entrenamiento de la fase 29 (nunca holdout).
Archivo con diversidad: distancia de pistas >= 4 frente a archivados
y frente a todo el corpus extreme existente (extreme, dual, f29new
train/holdout, hard, top375), tope 6 por solucion origen.

Uso (desde un clon limpio, tras `cargo build --release`):
  python3 corpus/extreme_f30.py --seed 20261234
"""
import argparse, json, math, os, random, re, subprocess, time

HERE = os.path.dirname(os.path.abspath(__file__))
G_RE = re.compile(rb"guesses=(\d+)")
S_RE = re.compile(rb"solved=(\d+)")


def run(solver, puzzle, flags, champ_flags=()):
    r = subprocess.run([solver] + list(champ_flags) + flags, input=(puzzle + "\n").encode(),
                       capture_output=True)
    return int(G_RE.search(r.stderr).group(1)), int(S_RE.search(r.stderr).group(1))


def to_str(grid):
    return "".join(str(v) if v else "." for v in grid)


def clue_dist(a, b):
    return sum(1 for x, y in zip(a, b) if (x == ".") != (y == "."))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--solver", default=os.path.join(HERE, "..", "target", "release", "yttem-sudoku"))
    ap.add_argument("--solver-flags", default="--v29champ",
                    help="flags del campeon contra el que se generan adversarios")
    ap.add_argument("--seed", type=int, default=20261234)
    ap.add_argument("--evals", type=int, default=200000)
    ap.add_argument("--target", type=int, default=140)
    ap.add_argument("--min-guesses", type=int, default=25)
    ap.add_argument("--out", default=os.path.join(HERE, "extreme_f30.jsonl"))
    ap.add_argument("--seed-file", action="append", default=[],
                    help="puzzles semilla (uno por linea); solucion via solver --print")
    args = ap.parse_args()
    rng = random.Random(args.seed)
    t0 = time.time()

    existing = []
    for name in ("yttem-extreme.txt", "yttem-extreme-dual.txt",
                 "yttem-extreme-f29new-train.txt",
                 "yttem-extreme-f29new-holdout.txt",
                 "yttem-hard.txt", "yttem-top375.txt"):
        existing += [l.strip() for l in open(os.path.join(HERE, "splits", name))
                     if len(l.strip()) == 81]
    for prev in ("extreme_f30.jsonl", "extreme_f30b.jsonl"):
        pp = os.path.join(HERE, prev)
        if os.path.exists(pp) and os.path.abspath(args.out) != os.path.abspath(pp):
            existing += [json.loads(l)["puzzle"] for l in open(pp)]
    existing = list(dict.fromkeys(existing))
    print(f"existentes para distancia: {len(existing)}", flush=True)

    seed_files = args.seed_file or [
        os.path.join(HERE, "splits", "yttem-extreme-f29-train.txt"),
        os.path.join(HERE, "splits", "yttem-extreme-f29new-train.txt"),
    ]
    puzzles = []
    for sf in seed_files:
        puzzles += [l.strip() for l in open(sf) if len(l.strip()) == 81]
    seeds = []
    for p in puzzles:
        r = subprocess.run([args.solver, "--print"], input=p + "\n",
                           capture_output=True, text=True)
        sol = r.stdout.strip().splitlines()[0]
        seeds.append({"puzzle": p, "solution": sol})
    rng.shuffle(seeds)
    print(f"semillas de {seed_files}: {len(seeds)}", flush=True)

    archive = {}
    archive_origin = {}
    seen = set()
    evals = 0
    chain_idx = 0
    stats = {"unique_ge25": 0, "unique_ge30": 0, "unique_ge35": 0,
             "unique_ge40": 0, "max_unique_g": 0, "count_checks": 0,
             "unique": 0}

    def record(puzzle, g, origin, sol):
        if g < args.min_guesses or puzzle in archive:
            return
        if sum(1 for o in archive_origin.values() if o == origin) >= 6:
            return
        for p in list(archive) + existing:
            if clue_dist(p, puzzle) < 4:
                return
        archive[puzzle] = {"puzzle": puzzle, "solution": sol,
                           "guesses_champ29": g,
                           "clues": sum(c.isdigit() for c in puzzle),
                           "origin": origin, "seed": args.seed}
        archive_origin[puzzle] = origin

    while evals < args.evals and len(archive) < args.target:
        seed_row = seeds[chain_idx % len(seeds)]
        origin = chain_idx % len(seeds)
        chain_idx += 1
        sol = [int(c) for c in seed_row["solution"]]
        grid = [int(c) if c.isdigit() else 0 for c in seed_row["puzzle"]]
        cur = to_str(grid)
        cur_g, _ = run(args.solver, cur, [], args.solver_flags.split())
        best, best_g, best_grid = cur, cur_g, grid[:]
        steps = 2500
        for step in range(steps):
            if evals >= args.evals or len(archive) >= args.target:
                break
            temp = 6.0 * (0.25 / 6.0) ** (step / steps)
            clues = [i for i, v in enumerate(grid) if v]
            empties = [i for i, v in enumerate(grid) if not v]
            g2 = grid[:]
            move = rng.random()
            if move < 0.55:
                g2[rng.choice(clues)] = 0
                j = rng.choice(empties); g2[j] = sol[j]
            elif move < 0.70:
                g2[rng.choice(clues)] = 0
            elif move < 0.90:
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
            g, _ = run(args.solver, cand, [], args.solver_flags.split())
            if g < max(6, cur_g - 12) and g < 18:
                continue
            stats["count_checks"] += 1
            _, solved = run(args.solver, cand, ["--count"])
            if solved != 1:
                continue
            stats["unique"] += 1
            stats["max_unique_g"] = max(stats["max_unique_g"], g)
            for th in (25, 30, 35, 40):
                if g >= th:
                    stats[f"unique_ge{th}"] += 1
            record(cand, g, origin, seed_row["solution"])
            delta = g - cur_g
            if delta >= 0 or rng.random() < math.exp(delta / max(temp, 0.05)):
                grid, cur, cur_g = g2, cand, g
                if g > best_g:
                    best, best_g, best_grid = cand, g, g2[:]
            if step % 700 == 699 and cur_g < best_g - 8:
                grid, cur, cur_g = best_grid[:], best, best_g
        print(f"cadena {chain_idx} origen {origin} best_g={best_g} "
              f"archivo={len(archive)} evals={evals} t={time.time()-t0:.0f}s",
              flush=True)

    recs = sorted(archive.values(), key=lambda r: -r["guesses_champ29"])
    with open(args.out, "w") as f:
        for r in recs:
            f.write(json.dumps(r) + "\n")
    gs = [r["guesses_champ29"] for r in recs]
    summary = {"seed": args.seed, "evals": evals, "archived": len(recs),
               "min_guesses": args.min_guesses,
               "guesses_mean": sum(gs) / max(len(gs), 1),
               "guesses_min": min(gs) if gs else 0,
               "guesses_max": max(gs) if gs else 0,
               "stats": stats, "seconds": time.time() - t0}
    with open(args.out.replace(".jsonl", "_summary.json"), "w") as f:
        json.dump(summary, f, indent=1)
    print(json.dumps(summary, indent=1))


if __name__ == "__main__":
    main()
