#!/usr/bin/env python3
"""Fase dual de la búsqueda extreme: objetivo combinado.

La fase 1 (extreme_search.py) optimizó solo guesses de nuestro
campeón y el resultado es duro para nosotros (media 40,9 guesses)
pero fácil para tdoku (media 4,25): sesgo del optimizador. Esta
fase optimiza log1p(guesses_campeón) + log1p(guesses_tdoku), con
tdoku como caja negra vía su librería compartida ya compilada
(API pública de example/solve.py; no se copia su código), buscando
tableros duros para ambos propagadores.

Archivo: extreme_dual_archive.jsonl (champ>=25 y tdoku>=8).
"""
import argparse
import ctypes
import json
import math
import os
import random
import subprocess
import time

HERE = os.path.dirname(os.path.abspath(__file__))
SOLVER = os.environ.get("YTTEM_SOLVER", "/tmp/yttem-sudoku-extreme")
_lib = ctypes.CDLL(os.path.expanduser(
    os.environ.get("TDOKU_LIB", "libtdoku_shared.so")))
_solve = _lib.TdokuSolverDpllTriadSimd
_solve.restype = ctypes.c_int


def tdoku_guesses(puzzle):
    sol = ctypes.create_string_buffer(82)
    g = ctypes.c_ulonglong(0)
    _solve(ctypes.c_char_p(puzzle.encode()), 2, 0, sol, ctypes.byref(g))
    return g.value


def champ_guesses(puzzle):
    r = subprocess.run([SOLVER, "--v18champ"], input=(puzzle + "\n").encode(),
                       capture_output=True)
    import re
    return int(re.search(rb"guesses=(\d+)", r.stderr).group(1))


def is_unique(puzzle):
    r = subprocess.run([SOLVER, "--count"], input=(puzzle + "\n").encode(),
                       capture_output=True)
    import re
    return int(re.search(rb"solved=(\d+)", r.stderr).group(1)) == 1


def score(gc, gt):
    return math.log1p(gc) + math.log1p(gt)


class Chain:
    def __init__(self, puzzle, solution, rng, archive, seen, origin, origins):
        self.sol = [int(c) for c in solution]
        self.grid = [int(c) if c.isdigit() else 0 for c in puzzle]
        self.rng, self.archive, self.seen = rng, archive, seen
        self.origin, self.origins = origin, origins
        self.cur = puzzle
        self.cur_gc = champ_guesses(puzzle)
        self.cur_gt = tdoku_guesses(puzzle)
        self.cur_s = score(self.cur_gc, self.cur_gt)
        self.best, self.best_s = puzzle, self.cur_s
        self.evals = 0
        self._record(puzzle, self.cur_gc, self.cur_gt)

    def _record(self, puzzle, gc, gt):
        if gc < 25 or gt < 8 or puzzle in self.archive:
            return
        mine = [p for p, o in self.origins.items() if o == self.origin]
        if len(mine) >= 80:
            return
        for p in mine:
            if sum(1 for a, b in zip(p, puzzle) if (a == ".") != (b == ".")) < 3:
                return
        self.archive[puzzle] = (gc, gt)
        self.origins[puzzle] = self.origin

    def mutate(self):
        rng, grid, sol = self.rng, self.grid, self.sol
        clues = [i for i, v in enumerate(grid) if v]
        empties = [i for i, v in enumerate(grid) if not v]
        g = grid[:]
        move = rng.random()
        if move < 0.55:
            g[rng.choice(clues)] = 0
            j = rng.choice(empties); g[j] = sol[j]
        elif move < 0.70:
            g[rng.choice(clues)] = 0
        elif move < 0.90:
            j = rng.choice(empties); g[j] = sol[j]
            for i in rng.sample(clues, 2):
                g[i] = 0
        else:
            k = rng.randint(2, 5)
            for j in rng.sample(empties, k):
                g[j] = sol[j]
            clues2 = [i for i, v in enumerate(g) if v]
            for i in rng.sample(clues2, min(len(clues2), k + rng.randint(0, 2))):
                g[i] = 0
        return g

    def step(self, temp):
        cand_grid = self.mutate()
        cand = "".join(str(v) if v else "." for v in cand_grid)
        if cand in self.seen:
            return
        self.seen.add(cand)
        self.evals += 1
        gt = tdoku_guesses(cand)
        if gt < 4 and self.cur_gt >= 8:
            return
        gc = champ_guesses(cand)
        s = score(gc, gt)
        if s < self.cur_s - 1.2 and not (gc >= 25 and gt >= 8):
            return
        if not is_unique(cand):
            return
        self._record(cand, gc, gt)
        if s >= self.cur_s or self.rng.random() < math.exp((s - self.cur_s) / max(temp, 0.02)):
            self.grid, self.cur = cand_grid, cand
            self.cur_gc, self.cur_gt, self.cur_s = gc, gt, s
            if s > self.best_s:
                self.best, self.best_s = cand, s

    def restart_from_best(self):
        self.grid = [int(c) if c.isdigit() else 0 for c in self.best]
        self.cur = self.best
        self.cur_gc = champ_guesses(self.best)
        self.cur_gt = tdoku_guesses(self.best)
        self.cur_s = self.best_s


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--minutes", type=float, default=12.0)
    ap.add_argument("--seed", type=int, default=20261229)
    ap.add_argument("--chains", type=int, default=24)
    args = ap.parse_args()
    out = os.path.join(HERE, "extreme_dual_archive.jsonl")
    archive, origins = {}, {}
    if os.path.exists(out):
        for l in open(out):
            r = json.loads(l)
            archive[r["puzzle"]] = (r["guesses_champ"], r["guesses_tdoku"])
    seen = set(archive)
    # Semillas: extreme de la fase 1 con más guesses tdoku + archivo dual.
    seeds = [json.loads(l) for l in open(os.path.join(HERE, "extreme.jsonl"))]
    for r in seeds:
        r["guesses_tdoku"] = tdoku_guesses(r["puzzle"])
    seeds.sort(key=lambda r: -score(r["guesses_champ"], r["guesses_tdoku"]))
    chosen = seeds[: args.chains]
    chains = []
    for i, s in enumerate(chosen):
        rng = random.Random(args.seed * 1_000_003 + i)
        chains.append(Chain(s["puzzle"], s["solution"], rng, archive, seen, i, origins))
        print(f"cadena {i}: champ={s['guesses_champ']} tdoku={s['guesses_tdoku']}", flush=True)

    def save():
        tmp = out + ".tmp"
        with open(tmp, "w") as f:
            for p, (gc, gt) in sorted(archive.items(), key=lambda kv: -score(*kv[1])):
                f.write(json.dumps({"puzzle": p, "guesses_champ": gc,
                                    "guesses_tdoku": gt, "seed": args.seed,
                                    "source": "yttem-extreme-dual"}) + "\n")
        os.replace(tmp, out)

    deadline = time.time() + args.minutes * 60
    t0 = last = time.time()
    rnd = 0
    while time.time() < deadline:
        rnd += 1
        phase = ((time.time() - t0) / 240.0) % 1.0
        temp = 0.45 * (1.0 - phase) + 0.05
        for ch in chains:
            for _ in range(120):
                ch.step(temp)
            if rnd % 6 == 0:
                ch.restart_from_best()
        if time.time() - last > 60:
            last = time.time()
            save()
            best = sorted(archive.values(), key=lambda v: -score(*v))[:5]
            print(f"[{time.time()-t0:.0f}s] evals={sum(c.evals for c in chains)} "
                  f"archivo={len(archive)} mejores(champ,tdoku)={best}", flush=True)
    save()
    print(f"FIN evals={sum(c.evals for c in chains)} archivo={len(archive)}", flush=True)


if __name__ == "__main__":
    main()
