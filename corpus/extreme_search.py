#!/usr/bin/env python3
"""Búsqueda dirigida de tableros extreme propios (YCI >= 65).

Recocido simulado / hill-climbing sobre el conjunto de pistas de un
tablero con solución única conocida:

- Estado: puzzle + su solución (las mutaciones solo añaden pistas
  tomadas de la solución o retiran pistas, así que la solución se
  preserva por construcción).
- Mutaciones: intercambiar una pista por una celda vacía, retirar
  una pista, añadir una pista y retirar dos, o perturbar (añadir k
  pistas y re-excavar al azar hasta minimalidad).
- Objetivo: guesses del campeón fase 18 (`--v18champ`), que es el
  componente dominante del YCI (peso 0,448). Unicidad verificada en
  cada candidato aceptable con `--count` (conteo con tope 2 de
  nuestro solver; solved=1 <=> solución única).
- Semillas: los tableros más duros del corpus piloto (por guesses),
  más excavaciones dirigidas nuevas si se pide. Todo reproducible
  desde la semilla maestra registrada.

Sesgo conocido y declarado: optimizar contra nuestro solver puede
producir tableros duros *para nosotros* más que duros en general.
Por eso el conjunto final se valida también con tdoku (caja negra)
en `validate_extreme.py` / informe: si tdoku también sufre, la
dureza es real y no un artefacto de nuestro propagador.

Uso:
  nice -n 19 python3 extreme_search.py --minutes 20 --seed 20261226
"""
import argparse
import json
import math
import os
import random
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
SOLVER = os.environ.get(
    "YTTEM_SOLVER",
    os.path.join(HERE, "..", "target", "release", "yttem-sudoku"),
)
_GUESSES_RE = re.compile(rb"guesses=(\d+)")
_SOLVED_RE = re.compile(rb"solved=(\d+)")


def run_solver(puzzle: str, flags) -> tuple[int, int]:
    for attempt in range(50):
        try:
            r = subprocess.run([SOLVER] + flags, input=(puzzle + "\n").encode(),
                               capture_output=True)
            break
        except FileNotFoundError:
            time.sleep(0.2)  # el binario puede estar recompilándose
    else:
        raise
    g = int(_GUESSES_RE.search(r.stderr).group(1))
    s = int(_SOLVED_RE.search(r.stderr).group(1))
    return g, s


def guesses_champ(puzzle: str) -> int:
    return run_solver(puzzle, ["--v18champ"])[0]


def is_unique(puzzle: str) -> bool:
    return run_solver(puzzle, ["--count"])[1] == 1


def to_str(grid) -> str:
    return "".join(str(v) if v else "." for v in grid)


class Chain:
    """Una cadena de recocido desde un tablero semilla."""

    def __init__(self, puzzle, solution, rng, archive, seen, origin=0, archive_origin=None):
        self.sol = [int(c) for c in solution]
        self.grid = [int(c) if c.isdigit() else 0 for c in puzzle]
        self.rng = rng
        self.archive = archive      # dict puzzle -> guesses (únicos)
        self.seen = seen            # puzzles ya evaluados (únicos o no)
        self.origin = origin
        self.archive_origin = archive_origin if archive_origin is not None else {}
        self.cur = to_str(self.grid)
        self.cur_g = guesses_champ(self.cur)
        self.best = self.cur
        self.best_g = self.cur_g
        self.evals = 0
        self._record(self.cur, self.cur_g)

    def _record(self, puzzle, g):
        if g < 27 or puzzle in self.archive:
            return
        # Diversidad: tope por solución origen y distancia mínima de
        # pistas frente a archivados del mismo origen, para que el
        # conjunto no sean 300 variantes casi idénticas de 8 rejillas.
        mine = [p for p, o in self.archive_origin.items() if o == self.origin]
        if len(mine) >= 80:
            return
        for p in mine:
            dist = sum(1 for a, b in zip(p, puzzle) if (a == '.') != (b == '.'))
            if dist < 3:
                return
        self.archive[puzzle] = g
        self.archive_origin[puzzle] = self.origin

    def mutate(self):
        rng, grid, sol = self.rng, self.grid, self.sol
        clues = [i for i, v in enumerate(grid) if v]
        empties = [i for i, v in enumerate(grid) if not v]
        g = grid[:]
        move = rng.random()
        if move < 0.55:
            # Intercambio: fuera una pista, dentro una celda vacía.
            g[rng.choice(clues)] = 0
            j = rng.choice(empties)
            g[j] = sol[j]
        elif move < 0.70:
            # Retirar una pista (si la unicidad aguanta, más densidad).
            g[rng.choice(clues)] = 0
        elif move < 0.90:
            # Añadir una y retirar dos: baja pistas con otra geometría.
            j = rng.choice(empties)
            g[j] = sol[j]
            for i in rng.sample(clues, 2):
                g[i] = 0
        else:
            # Perturbación: añadir k pistas y re-excavar k+extra al
            # azar (la unicidad se comprueba solo al final; si falla,
            # el candidato se descarta entero).
            k = rng.randint(2, 5)
            for j in rng.sample(empties, k):
                g[j] = sol[j]
            clues2 = [i for i, v in enumerate(g) if v]
            for i in rng.sample(clues2, min(len(clues2), k + rng.randint(0, 2))):
                g[i] = 0
        return g

    def step(self, temp):
        cand_grid = self.mutate()
        cand = to_str(cand_grid)
        if cand in self.seen:
            return
        self.seen.add(cand)
        self.evals += 1
        g = guesses_champ(cand)
        # Solo merece comprobar unicidad si el objetivo es plausible.
        if g < max(6, self.cur_g - 12) and g < 18:
            return
        if not is_unique(cand):
            return
        self._record(cand, g)
        delta = g - self.cur_g
        if delta >= 0 or self.rng.random() < math.exp(delta / max(temp, 0.05)):
            self.grid = cand_grid
            self.cur = cand
            self.cur_g = g
            if g > self.best_g:
                self.best, self.best_g = cand, g

    def restart_from_best(self):
        self.grid = [int(c) if c.isdigit() else 0 for c in self.best]
        self.cur, self.cur_g = self.best, self.best_g


def load_seeds(min_guesses=8):
    rows = [json.loads(l) for l in open(os.path.join(HERE, "corpus.jsonl"))]
    rows = [r for r in rows if r["guesses_champ"] >= min_guesses]
    rows.sort(key=lambda r: -r["guesses_champ"])
    return rows


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--minutes", type=float, default=20.0)
    ap.add_argument("--seed", type=int, default=20261226)
    ap.add_argument("--chains", type=int, default=24)
    ap.add_argument("--out", default=os.path.join(HERE, "extreme_archive.jsonl"))
    ap.add_argument("--resume", action="store_true",
                    help="conservar el archivo existente y seguir añadiendo")
    args = ap.parse_args()

    rng_master = random.Random(args.seed)
    seeds = load_seeds()
    print(f"semillas del piloto con guesses>=8: {len(seeds)}", flush=True)
    # Mezcla: las más duras primero, pero con variedad de soluciones.
    chosen = []
    if args.resume and os.path.exists(args.out):
        arch = [json.loads(l) for l in open(args.out)]
        arch.sort(key=lambda r: -r["guesses_champ"])
        for r in arch[: args.chains // 2]:
            sol = subprocess.run([SOLVER, "--v18champ", "--print"],
                                 input=r["puzzle"] + "\n",
                                 capture_output=True, text=True).stdout.strip()
            if len(sol) == 81:
                chosen.append({"puzzle": r["puzzle"], "solution": sol,
                               "guesses_champ": r["guesses_champ"],
                               "clues": sum(c.isdigit() for c in r["puzzle"]),
                               "strategy": "archive"})
    rest = seeds[: max(args.chains, 8)]
    rng_master.shuffle(rest)
    chosen = (chosen + rest)[: args.chains]

    archive = {}
    if args.resume and os.path.exists(args.out):
        for l in open(args.out):
            r = json.loads(l)
            archive[r["puzzle"]] = r["guesses_champ"]
        print(f"archivo previo: {len(archive)} tableros", flush=True)
    seen = set(archive)
    archive_origin = {}
    chains = []
    for i, s in enumerate(chosen):
        rng = random.Random(args.seed * 1_000_003 + i)
        chains.append(Chain(s["puzzle"], s["solution"], rng, archive, seen, origin=i, archive_origin=archive_origin))
        print(f"cadena {i}: semilla guesses={s['guesses_champ']} "
              f"clues={s['clues']} {s['strategy']}", flush=True)

    deadline = time.time() + args.minutes * 60
    t0 = time.time()
    round_no = 0
    last_save = time.time()
    while time.time() < deadline:
        round_no += 1
        # Temperatura cíclica: enfriar y recalentar para escapar.
        phase = ((time.time() - t0) / 240.0) % 1.0
        temp = 3.0 * (1.0 - phase) + 0.3
        for ch in chains:
            for _ in range(120):
                ch.step(temp)
            if round_no % 6 == 0:
                ch.restart_from_best()
        if time.time() - last_save > 60:
            last_save = time.time()
            save_archive(args.out, archive, chains, args)
            best = sorted(archive.values(), reverse=True)[:5]
            print(f"[{time.time()-t0:.0f}s] evals={sum(c.evals for c in chains)} "
                  f"archivo={len(archive)} mejores guesses={best} "
                  f"temp={temp:.2f}", flush=True)
    save_archive(args.out, archive, chains, args)
    gs = sorted(archive.values(), reverse=True)
    print(f"FIN evals={sum(c.evals for c in chains)} archivo={len(archive)} "
          f"guesses: max={gs[0] if gs else 0} "
          f">=50:{sum(g>=50 for g in gs)} >=40:{sum(g>=40 for g in gs)} "
          f">=30:{sum(g>=30 for g in gs)} >=25:{sum(g>=25 for g in gs)}",
          flush=True)


def save_archive(path, archive, chains, args):
    sol_of = {}
    for ch in chains:
        sol_of[ch.best] = "".join(str(v) for v in ch.sol)
    # La solución de cada tablero archivado se recupera resolviéndolo
    # en la fase de clasificación; aquí basta puzzle+guesses+semilla.
    tmp = path + ".tmp"
    with open(tmp, "w") as f:
        for puzzle, g in sorted(archive.items(), key=lambda kv: -kv[1]):
            f.write(json.dumps({
                "puzzle": puzzle,
                "guesses_champ": g,
                "source": "yttem-extreme-search",
                "seed": args.seed,
            }) + "\n")
    os.replace(tmp, path)


if __name__ == "__main__":
    main()
