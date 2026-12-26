#!/usr/bin/env python3
"""Corpus YTTEM de tableros de sudoku generados y clasificados.

Genera tableros con solución única (rejilla completa aleatoria +
excavación de huecos verificando unicidad con conteo con tope 2),
los clasifica con métricas medidas con nuestro solver (campeón
fase 18 fijado con --v18champ y modo --v13logic) y métricas
estructurales, define el índice de complejidad YTTEM (YCI) con
pesos ajustados por regresión sobre el tiempo medido, y escribe
SQLite + JSONL/CSV + splits por banda. También clasifica los
datasets de tdoku (Top1465 y Forum Hardest) con la misma escala
para el análisis de coherencia.

Uso:
  python3 generate.py build [--seed N] [--scale F] [--out DIR]
  python3 generate.py analyze [--out DIR]   # recalcula índice/BBDD
                                            # desde la caché cruda

Sin dependencias fuera de la stdlib. El binario del solver se
busca en ../target/release/yttem-sudoku (o $YTTEM_SOLVER).
"""
import argparse
import csv
import json
import math
import os
import random
import re
import sqlite3
import subprocess
import sys
import time

ROWS = [i // 9 for i in range(81)]
COLS = [i % 9 for i in range(81)]
BOX = [(i // 27) * 3 + (i % 9) // 3 for i in range(81)]
UNITS = (
    [[r * 9 + c for c in range(9)] for r in range(9)]
    + [[r * 9 + c for r in range(9)] for c in range(9)]
    + [
        [(br + dr) * 9 + bc + dc for dr in range(3) for dc in range(3)]
        for br in (0, 3, 6)
        for bc in (0, 3, 6)
    ]
)
SOLVER = os.environ.get(
    "YTTEM_SOLVER",
    os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "target", "release", "yttem-sudoku"),
)

# ---------------------------------------------------------------- generación

def full_grid(rng):
    """Rejilla completa aleatoria por backtracking MRV con orden aleatorio."""
    grid = [0] * 81
    row = [0] * 9; col = [0] * 9; box = [0] * 9

    def bt(n):
        if n == 81:
            return True
        best = -1; bestmask = 0; bestcnt = 10
        for i in range(81):
            if grid[i] == 0:
                m = 0x1FF & ~(row[ROWS[i]] | col[COLS[i]] | box[BOX[i]])
                cnt = bin(m).count("1")
                if cnt < bestcnt:
                    bestcnt = cnt; best = i; bestmask = m
                    if cnt <= 1:
                        break
        if bestcnt == 0:
            return False
        ds = [d for d in range(9) if bestmask >> d & 1]
        rng.shuffle(ds)
        i = best
        for d in ds:
            bit = 1 << d
            grid[i] = d + 1; row[ROWS[i]] |= bit; col[COLS[i]] |= bit; box[BOX[i]] |= bit
            if bt(n + 1):
                return True
            grid[i] = 0; row[ROWS[i]] &= ~bit; col[COLS[i]] &= ~bit; box[BOX[i]] &= ~bit
        return False

    bt(0)
    return grid


def count_solutions(grid, cap=2):
    """Cuenta soluciones hasta `cap` (MRV con máscaras de bits)."""
    g = grid[:]
    row = [0] * 9; col = [0] * 9; box = [0] * 9
    empties = []
    for i, v in enumerate(g):
        if v:
            bit = 1 << (v - 1)
            if row[ROWS[i]] & bit or col[COLS[i]] & bit or box[BOX[i]] & bit:
                return 0
            row[ROWS[i]] |= bit; col[COLS[i]] |= bit; box[BOX[i]] |= bit
        else:
            empties.append(i)
    cnt = 0

    def bt():
        nonlocal cnt
        if cnt >= cap:
            return
        best = -1; bestmask = 0; bestcnt = 10
        for i in empties:
            if g[i] == 0:
                m = 0x1FF & ~(row[ROWS[i]] | col[COLS[i]] | box[BOX[i]])
                c = bin(m).count("1")
                if c < bestcnt:
                    bestcnt = c; best = i; bestmask = m
                    if c <= 1:
                        break
        if best == -1:
            cnt += 1
            return
        if bestcnt == 0:
            return
        i = best; m = bestmask
        while m:
            bit = m & -m; m &= m - 1
            g[i] = bit.bit_length()
            row[ROWS[i]] |= bit; col[COLS[i]] |= bit; box[BOX[i]] |= bit
            bt()
            g[i] = 0; row[ROWS[i]] &= ~bit; col[COLS[i]] &= ~bit; box[BOX[i]] &= ~bit
            if cnt >= cap:
                return

    bt()
    return cnt


def dig(solution, rng, target_clues, symmetric=False):
    """Excava huecos preservando solución única hasta `target_clues`
    (o hasta que ninguna excavación más preserve la unicidad)."""
    g = solution[:]
    clues = 81
    order = list(range(81))
    rng.shuffle(order)
    for i in order:
        if clues <= target_clues:
            break
        cells = [i]
        if symmetric and 80 - i != i:
            cells.append(80 - i)
        if any(g[c] == 0 for c in cells):
            continue
        if clues - len(cells) < target_clues:
            continue
        saved = [g[c] for c in cells]
        for c in cells:
            g[c] = 0
        if count_solutions(g, 2) == 1:
            clues -= len(cells)
        else:
            for c, v in zip(cells, saved):
                g[c] = v
    return g, clues


def dig_directed(solution, rng, sample=6):
    """Excavación dirigida: tras bajar a 35 pistas al azar, en cada paso
    prueba `sample` excavaciones candidatas que preservan la unicidad y
    elige la que más resistencia a singles deja (menor fracción de
    huecos resueltos por naked+hidden singles). Produce tableros
    sistemáticamente más duros que la excavación aleatoria mínima,
    a ~4x su coste."""
    g = solution[:]
    clues = 81
    remaining = list(range(81))
    rng.shuffle(remaining)
    for i in list(remaining):
        if clues <= 35:
            break
        v = g[i]; g[i] = 0
        if count_solutions(g, 2) == 1:
            clues -= 1; remaining.remove(i)
        else:
            g[i] = v
    while True:
        cands = [i for i in remaining if g[i]]
        if not cands:
            break
        rng.shuffle(cands)
        best = None; best_score = None
        for i in cands[:sample]:
            v = g[i]; g[i] = 0
            if count_solutions(g, 2) == 1:
                p = "".join(str(x) if x else "." for x in g)
                score = 1.0 - structural_metrics(p)["singles_resolved_frac"]
                if best_score is None or score > best_score:
                    best_score = score; best = i
            g[i] = v
        if best is None:
            progressed = False
            for i in cands:
                v = g[i]; g[i] = 0
                if count_solutions(g, 2) == 1:
                    clues -= 1; remaining.remove(i); progressed = True
                    break
                g[i] = v
            if not progressed:
                break
        else:
            g[best] = 0; clues -= 1; remaining.remove(best)
    return g, clues


STRATEGIES = [
    # nombre, cuota base, rango de pistas objetivo, prob. simetría rotacional
    ("easy-dig",     1000, (38, 45), 0.30),
    ("medium-dig",   1000, (30, 35), 0.30),
    ("hard-dig",     1200, (24, 28), 0.20),
    ("minimal-dig",  1400, (17, 17), 0.15),
    ("directed-dig",  700, (17, 17), 0.00),
]


def generate_pool(seed, scale):
    pool = []
    seen = set()
    idx = 0
    for name, quota, (lo, hi), psym in STRATEGIES:
        n = max(1, int(round(quota * scale)))
        made = 0
        attempts = 0
        while made < n:
            attempts += 1
            pseed = seed * 1_000_003 + idx
            idx += 1
            rng = random.Random(pseed)
            sol = full_grid(rng)
            target = rng.randint(lo, hi)
            symmetric = rng.random() < psym
            if name == "directed-dig":
                g, clues = dig_directed(sol, rng)
            else:
                g, clues = dig(sol, rng, target, symmetric)
            puzzle = "".join(str(v) if v else "." for v in g)
            if puzzle in seen:
                continue
            seen.add(puzzle)
            pool.append({
                "puzzle": puzzle,
                "solution": "".join(str(v) for v in sol),
                "source": "yttem-generated",
                "strategy": name,
                "seed": pseed,
                "symmetry": "rotational" if symmetric else "none",
                "target_clues": target,
            })
            made += 1
        print(f"  {name}: {made} tableros ({attempts} intentos)", flush=True)
    return pool

# ---------------------------------------------------------------- métricas

def structural_metrics(puzzle):
    grid = [int(ch) if ch.isdigit() and ch != "0" else 0 for ch in puzzle]
    clues = sum(1 for v in grid if v)
    empties = 81 - clues
    row = [0] * 9; col = [0] * 9; box = [0] * 9
    for i, v in enumerate(grid):
        if v:
            bit = 1 << (v - 1)
            row[ROWS[i]] |= bit; col[COLS[i]] |= bit; box[BOX[i]] |= bit
    cand = {}
    for i in range(81):
        if grid[i] == 0:
            m = 0x1FF & ~(row[ROWS[i]] | col[COLS[i]] | box[BOX[i]])
            cand[i] = {d + 1 for d in range(9) if m >> d & 1}
    root_candidates = sum(len(c) for c in cand.values())
    root_entropy = sum(math.log2(len(c)) for c in cand.values() if len(c) > 1)
    bivalue = sum(1 for c in cand.values() if len(c) == 2)

    # Propagación solo con naked + hidden singles.
    g = grid[:]
    cand = {i: set(c) for i, c in cand.items()}
    resolved = 0
    changed = True
    while changed:
        changed = False
        for i in list(cand):
            if len(cand[i]) == 1:
                v = next(iter(cand[i]))
                g[i] = v; del cand[i]; resolved += 1; changed = True
                for unit in UNITS:
                    if i in unit:
                        for j in unit:
                            if j in cand:
                                cand[j].discard(v)
        for unit in UNITS:
            for d in range(1, 10):
                places = [i for i in unit if i in cand and d in cand[i]]
                if len(places) == 1 and len(cand[places[0]]) > 1:
                    cand[places[0]] = {d}
                    changed = True
    return {
        "clues": clues,
        "empties": empties,
        "root_candidates": root_candidates,
        "root_entropy": round(root_entropy, 4),
        "mean_entropy": round(root_entropy / empties, 4) if empties else 0.0,
        "bivalue_root": bivalue,
        "singles_resolved": resolved,
        "singles_resolved_frac": round(resolved / empties, 4) if empties else 1.0,
        "solved_by_singles": 1 if resolved == empties else 0,
    }


_GUESSES_RE = re.compile(r"guesses=(\d+)")
_US_RE = re.compile(r"us_per=([0-9.]+)")
_SOLVED_RE = re.compile(r"solved=(\d+)")


def run_solver(puzzle, flags):
    r = subprocess.run([SOLVER] + flags, input=puzzle + "\n",
                       capture_output=True, text=True)
    g = int(_GUESSES_RE.search(r.stderr).group(1))
    us = float(_US_RE.search(r.stderr).group(1))
    solved = int(_SOLVED_RE.search(r.stderr).group(1))
    return g, us, solved


def solver_metrics(puzzle):
    g_champ, _, solved = run_solver(puzzle, ["--v18champ"])
    g_logic, _, _ = run_solver(puzzle, ["--v13logic"])
    # Tiempo por tablero: repetir dentro de un solo proceso para
    # amortizar el spawn; us_per del solver excluye el parseo.
    if g_champ == 0:
        repeat = 300
    elif g_champ < 5:
        repeat = 200
    elif g_champ < 20:
        repeat = 100
    elif g_champ < 100:
        repeat = 50
    else:
        repeat = 20
    _, us, _ = run_solver(puzzle, ["--v18champ", "-r", str(repeat)])
    return {
        "guesses_champ": g_champ,
        "guesses_logic": g_logic,
        "branch_nodes_lb": g_champ + 1,
        "propagation_only": 1 if g_champ == 0 else 0,
        "time_us_champ": us,
        "time_repeat": repeat,
        "solved": solved,
    }


def classify(records, label):
    out = []
    t0 = time.time()
    for k, rec in enumerate(records):
        m = dict(rec)
        m.update(structural_metrics(rec["puzzle"]))
        m.update(solver_metrics(rec["puzzle"]))
        out.append(m)
        if (k + 1) % 500 == 0:
            print(f"  {label}: {k + 1}/{len(records)} clasificados "
                  f"({time.time() - t0:.0f}s)", flush=True)
    return out

# ---------------------------------------------------------------- índice YCI

COMPONENTS = ["effort_champ", "effort_logic", "density", "entropy", "resistance", "bivalue"]


def components(m):
    return {
        "effort_champ": min(1.0, math.log1p(m["guesses_champ"]) / math.log1p(150)),
        "effort_logic": min(1.0, math.log1p(m["guesses_logic"]) / math.log1p(80)),
        "density": min(1.0, m["empties"] / 64),
        "entropy": m["mean_entropy"] / math.log2(9),
        "resistance": 1.0 - m["singles_resolved_frac"],
        "bivalue": (m["bivalue_root"] / m["empties"]) if m["empties"] else 0.0,
    }


def solve_linear(a, b):
    n = len(b)
    aug = [row[:] + [b[i]] for i, row in enumerate(a)]
    for c in range(n):
        piv = max(range(c, n), key=lambda r: abs(aug[r][c]))
        aug[c], aug[piv] = aug[piv], aug[c]
        d = aug[c][c]
        aug[c] = [x / d for x in aug[c]]
        for r in range(n):
            if r != c and aug[r][c]:
                f = aug[r][c]
                aug[r] = [x - f * y for x, y in zip(aug[r], aug[c])]
    return [aug[i][n] for i in range(n)]


def fit_weights(records):
    """Ridge sobre log(tiempo) con los componentes; pesos positivos
    normalizados, con suelo 0.03 por componente para que la escala
    siga siendo multivariable aunque un componente no prediga tiempo."""
    xs = [[components(m)[c] for c in COMPONENTS] for m in records]
    ys = [math.log(max(m["time_us_champ"], 0.05)) for m in records]
    k = len(COMPONENTS)
    # Ecuaciones normales con intercepto y ridge lambda=1.0
    a = [[0.0] * (k + 1) for _ in range(k + 1)]
    b = [0.0] * (k + 1)
    for x, y in zip(xs, ys):
        v = [1.0] + x
        for i in range(k + 1):
            b[i] += v[i] * y
            for j in range(k + 1):
                a[i][j] += v[i] * v[j]
    for i in range(1, k + 1):
        a[i][i] += 1.0
    beta = solve_linear(a, b)
    raw = {c: max(beta[i + 1], 0.0) for i, c in enumerate(COMPONENTS)}
    total = sum(raw.values()) or 1.0
    weights = {c: 0.03 + 0.82 * (raw[c] / total) for c in COMPONENTS}
    s = sum(weights.values())
    weights = {c: w / s for c, w in weights.items()}
    # R2 del ajuste completo
    ybar = sum(ys) / len(ys)
    ss_tot = sum((y - ybar) ** 2 for y in ys)
    ss_res = 0.0
    for x, y in zip(xs, ys):
        pred = beta[0] + sum(beta[i + 1] * x[i] for i in range(k))
        ss_res += (y - pred) ** 2
    return weights, {"ridge_beta": dict(zip(COMPONENTS, beta[1:])),
                     "intercept": beta[0], "r2_log_time": 1 - ss_res / ss_tot}


# Bandas absolutas ancladas a los datasets de referencia: la mediana de
# Top1465 cae en "hard" y la de Forum Hardest en "extreme" (ver README).
BANDS = [("easy", 0.0), ("medium", 20.0), ("hard", 40.0), ("extreme", 65.0)]


def band_of(yci):
    band = "easy"
    for name, lo in BANDS:
        if yci >= lo:
            band = name
    return band


def apply_index(records, weights):
    for m in records:
        comp = components(m)
        m["components"] = {c: round(comp[c], 4) for c in COMPONENTS}
        m["yci"] = round(100.0 * sum(weights[c] * comp[c] for c in COMPONENTS), 2)
        m["band"] = band_of(m["yci"])
    return records

# ---------------------------------------------------------------- estadística

def ranks(xs):
    order = sorted(range(len(xs)), key=lambda i: xs[i])
    r = [0.0] * len(xs)
    i = 0
    while i < len(order):
        j = i
        while j + 1 < len(order) and xs[order[j + 1]] == xs[order[i]]:
            j += 1
        avg = (i + j) / 2 + 1
        for k in range(i, j + 1):
            r[order[k]] = avg
        i = j + 1
    return r


def pearson(xs, ys):
    n = len(xs)
    mx = sum(xs) / n; my = sum(ys) / n
    num = sum((x - mx) * (y - my) for x, y in zip(xs, ys))
    den = math.sqrt(sum((x - mx) ** 2 for x in xs) * sum((y - my) ** 2 for y in ys))
    return num / den if den else 0.0


def spearman(xs, ys):
    return pearson(ranks(xs), ranks(ys))


def quantile(xs, q):
    s = sorted(xs)
    if not s:
        return None
    pos = q * (len(s) - 1)
    lo = int(math.floor(pos)); hi = int(math.ceil(pos))
    return s[lo] if lo == hi else s[lo] + (s[hi] - s[lo]) * (pos - lo)


def summarize(records):
    def stats(key):
        xs = [m[key] for m in records]
        return {"min": min(xs), "p25": quantile(xs, .25), "median": quantile(xs, .5),
                "p75": quantile(xs, .75), "p90": quantile(xs, .9), "max": max(xs),
                "mean": sum(xs) / len(xs)}
    bands = {}
    for name, _ in BANDS:
        bands[name] = sum(1 for m in records if m["band"] == name)
    return {
        "n": len(records),
        "bands": bands,
        "clues": stats("clues"),
        "guesses_champ": stats("guesses_champ"),
        "guesses_logic": stats("guesses_logic"),
        "time_us_champ": stats("time_us_champ"),
        "yci": stats("yci"),
        "propagation_only_frac": sum(m["propagation_only"] for m in records) / len(records),
        "solved_by_singles_frac": sum(m["solved_by_singles"] for m in records) / len(records),
        "spearman_yci_time": spearman([m["yci"] for m in records],
                                      [m["time_us_champ"] for m in records]),
        "spearman_yci_guesses": spearman([m["yci"] for m in records],
                                         [m["guesses_champ"] for m in records]),
        "spearman_clues_guesses": spearman([m["clues"] for m in records],
                                           [m["guesses_champ"] for m in records]),
        "spearman_guesses_time": spearman([m["guesses_champ"] for m in records],
                                          [m["time_us_champ"] for m in records]),
    }

# ---------------------------------------------------------------- salidas

FIELDS = ["puzzle", "solution", "source", "strategy", "seed", "symmetry",
          "target_clues", "clues", "empties", "band", "yci",
          "guesses_champ", "guesses_logic", "branch_nodes_lb",
          "propagation_only", "solved_by_singles", "singles_resolved_frac",
          "root_candidates", "root_entropy", "mean_entropy", "bivalue_root",
          "time_us_champ"]


def write_exports(own, external, outdir):
    with open(os.path.join(outdir, "corpus.jsonl"), "w") as f:
        for m in own:
            f.write(json.dumps({k: m.get(k) for k in FIELDS} | {"components": m["components"]}) + "\n")
    with open(os.path.join(outdir, "corpus.csv"), "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=FIELDS)
        w.writeheader()
        for m in own:
            w.writerow({k: m.get(k) for k in FIELDS})
    with open(os.path.join(outdir, "tdoku_classified.jsonl"), "w") as f:
        for m in external:
            f.write(json.dumps({k: m.get(k) for k in FIELDS} | {"components": m["components"]}) + "\n")
    with open(os.path.join(outdir, "tdoku_classified.csv"), "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=FIELDS)
        w.writeheader()
        for m in external:
            w.writerow({k: m.get(k) for k in FIELDS})
    # Splits por banda (solo puzzles, formato estándar de benchmark),
    # tope 1465 por banda con muestreo uniforme por YCI.
    os.makedirs(os.path.join(outdir, "splits"), exist_ok=True)
    split_info = {}
    for name, _ in BANDS:
        rows = sorted([m for m in own if m["band"] == name], key=lambda m: m["yci"])
        if len(rows) > 1465:
            step = len(rows) / 1465
            rows = [rows[int(i * step)] for i in range(1465)]
        with open(os.path.join(outdir, "splits", f"yttem-{name}.txt"), "w") as f:
            for m in rows:
                f.write(m["puzzle"] + "\n")
        split_info[name] = len(rows)
    top = sorted(own, key=lambda m: -m["yci"])[:375]
    with open(os.path.join(outdir, "splits", "yttem-top375.txt"), "w") as f:
        for m in top:
            f.write(m["puzzle"] + "\n")
    split_info["top375"] = len(top)
    return split_info


def write_db(own, external, meta, outdir):
    path = os.path.join(outdir, "corpus.sqlite")
    if os.path.exists(path):
        os.remove(path)
    db = sqlite3.connect(path)
    cols = ", ".join(f"{c} {'TEXT' if c in ('puzzle','solution','source','strategy','symmetry','band') else 'REAL'}" for c in FIELDS)
    db.execute(f"CREATE TABLE puzzles (id INTEGER PRIMARY KEY, {cols}, components TEXT)")
    db.execute(f"CREATE TABLE external_puzzles (id INTEGER PRIMARY KEY, {cols}, components TEXT)")
    db.execute("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT)")
    for table, records in (("puzzles", own), ("external_puzzles", external)):
        ph = ", ".join("?" for _ in FIELDS)
        db.executemany(
            f"INSERT INTO {table} ({', '.join(FIELDS)}, components) VALUES ({ph}, ?)",
            [[m.get(k) for k in FIELDS] + [json.dumps(m["components"])] for m in records],
        )
    db.executemany("INSERT INTO meta VALUES (?, ?)",
                   [(k, json.dumps(v)) for k, v in meta.items()])
    db.execute("""CREATE VIEW band_summary AS
        SELECT band, COUNT(*) n, AVG(clues) avg_clues, AVG(yci) avg_yci,
               AVG(guesses_champ) avg_guesses, AVG(time_us_champ) avg_time_us
        FROM puzzles GROUP BY band""")
    db.commit()
    db.close()
    return path

# ---------------------------------------------------------------- pipeline

def load_tdoku():
    base = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "data", "data")
    out = []
    for dataset, fname in (("top1465", "puzzles3_magictour_top1465"),
                           ("forum-hardest", "puzzles6_forum_hardest_1106")):
        with open(os.path.join(base, fname)) as f:
            for line in f:
                line = line.strip()
                if len(line) == 81 and all(c.isdigit() or c == "." for c in line):
                    out.append({"puzzle": line, "solution": None,
                                "source": f"tdoku-{dataset}", "strategy": dataset,
                                "seed": None, "symmetry": None, "target_clues": None})
    return out


def analyze(outdir):
    with open(os.path.join(outdir, "raw_own.json")) as f:
        own = json.load(f)
    with open(os.path.join(outdir, "raw_external.json")) as f:
        external = json.load(f)
    with open(os.path.join(outdir, "build_meta.json")) as f:
        build_meta = json.load(f)

    weights, fit = fit_weights(own + external)
    apply_index(own, weights)
    apply_index(external, weights)

    analysis = {
        "weights": weights,
        "fit": fit,
        "bands_thresholds": BANDS,
        "own": summarize(own),
        "top1465": summarize([m for m in external if m["strategy"] == "top1465"]),
        "forum": summarize([m for m in external if m["strategy"] == "forum-hardest"]),
    }
    # Coherencia: solapes entre corpus propio y Forum/Top1465
    forum_yci = sorted(m["yci"] for m in external if m["strategy"] == "forum-hardest")
    top_yci = sorted(m["yci"] for m in external if m["strategy"] == "top1465")
    analysis["coherence"] = {
        "own_frac_above_forum_median_yci":
            sum(1 for m in own if m["yci"] >= quantile(forum_yci, .5)) / len(own),
        "own_frac_above_top1465_median_yci":
            sum(1 for m in own if m["yci"] >= quantile(top_yci, .5)) / len(own),
        "own_max_yci": max(m["yci"] for m in own),
        "forum_median_yci": quantile(forum_yci, .5),
        "top1465_median_yci": quantile(top_yci, .5),
        "own_max_guesses_champ": max(m["guesses_champ"] for m in own),
        "forum_median_guesses_champ": quantile(
            [m["guesses_champ"] for m in external if m["strategy"] == "forum-hardest"], .5),
    }
    split_info = write_exports(own, external, outdir)
    analysis["splits"] = split_info
    meta = {"build": build_meta, "weights": weights, "fit": fit,
            "bands": BANDS, "analysis": analysis}
    write_db(own, external, meta, outdir)
    with open(os.path.join(outdir, "analysis.json"), "w") as f:
        json.dump(analysis, f, indent=1)
    print(json.dumps(analysis, indent=1))
    return analysis


def build(seed, scale, outdir):
    os.makedirs(outdir, exist_ok=True)
    t0 = time.time()
    print("Generando pool…", flush=True)
    pool = generate_pool(seed, scale)
    t_gen = time.time() - t0
    print(f"Pool: {len(pool)} tableros en {t_gen:.0f}s. Clasificando…", flush=True)
    own = classify(pool, "propio")
    print("Clasificando datasets tdoku…", flush=True)
    external = classify(load_tdoku(), "tdoku")
    # Verificación: unicidad ya garantizada al excavar; solución coherente
    for m in own:
        assert m["solved"] == 1
        assert all(p == "." or p == s for p, s in zip(m["puzzle"], m["solution"]))
    with open(os.path.join(outdir, "raw_own.json"), "w") as f:
        json.dump(own, f)
    with open(os.path.join(outdir, "raw_external.json"), "w") as f:
        json.dump(external, f)
    with open(os.path.join(outdir, "build_meta.json"), "w") as f:
        json.dump({"seed": seed, "scale": scale, "n_own": len(own),
                   "n_external": len(external),
                   "generation_seconds": round(t_gen, 1),
                   "solver": SOLVER, "champion_flag": "--v18champ",
                   "logic_flag": "--v13logic",
                   "date": time.strftime("%Y-%m-%d")}, f, indent=1)
    print(f"Clasificación terminada en {time.time() - t0:.0f}s total. Analizando…")
    analyze(outdir)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["build", "analyze"])
    ap.add_argument("--seed", type=int, default=20261225)
    ap.add_argument("--scale", type=float, default=1.0,
                    help="factor sobre las cuotas base (5600 tableros a 1.0)")
    ap.add_argument("--out", default=os.path.dirname(os.path.abspath(__file__)))
    a = ap.parse_args()
    if a.cmd == "build":
        build(a.seed, a.scale, a.out)
    else:
        analyze(a.out)
