#!/usr/bin/env python3
"""Clasifica el archivo de la búsqueda extreme y construye el split.

- Verifica unicidad de cada tablero (--count, tope 2) y obtiene su
  solución (--print), validándola contra las pistas y las 27 unidades.
- Clasifica con las mismas métricas y pesos YCI del piloto
  (generate.py + analysis.json), sin reajustar la escala.
- Escribe extreme.jsonl/.csv (YCI>=65), splits/yttem-extreme.txt y
  actualiza splits/yttem-top375.txt con los 375 propios más duros
  (piloto + extreme), conservando el anterior como
  splits/yttem-top375-pilot.txt.
- Sin duplicados exactos ni contra el corpus piloto.
"""
import csv
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import generate as G  # noqa: E402

SOLVER = G.SOLVER


def batch(flags, puzzles):
    r = subprocess.run([SOLVER] + flags, input="\n".join(puzzles) + "\n",
                       capture_output=True, text=True)
    return r


def valid_solution(puzzle, sol):
    if len(sol) != 81 or not sol.isdigit():
        return False
    for p, s in zip(puzzle, sol):
        if p.isdigit() and p != "0" and p != s:
            return False
    for unit in G.UNITS:
        if sorted(sol[i] for i in unit) != list("123456789"):
            return False
    return True


def main():
    archive = [json.loads(l) for l in open(os.path.join(HERE, "extreme_archive.jsonl"))]
    pilot = [json.loads(l) for l in open(os.path.join(HERE, "corpus.jsonl"))]
    pilot_set = {r["puzzle"] for r in pilot}
    seen, cand = set(), []
    for r in archive:
        p = r["puzzle"]
        if p not in seen and p not in pilot_set:
            seen.add(p)
            cand.append(r)
    print(f"archivo {len(archive)} -> candidatos únicos no-piloto {len(cand)}")

    puzzles = [r["puzzle"] for r in cand]
    # Unicidad en lote: solved = nº con solución única exacta.
    r = batch(["--count"], puzzles)
    print("count:", r.stderr.strip())
    # Soluciones en lote (solo imprime las resueltas; unicidad ya
    # verificada tablero a tablero abajo para los que entren).
    sols = batch(["--v18champ", "--print"], puzzles).stdout.split()
    assert len(sols) == len(puzzles), (len(sols), len(puzzles))

    weights = json.load(open(os.path.join(HERE, "analysis.json")))["weights"]
    records = []
    for rec, sol in zip(cand, sols):
        assert valid_solution(rec["puzzle"], sol), rec["puzzle"]
        records.append({
            "puzzle": rec["puzzle"], "solution": sol,
            "source": "yttem-extreme-search", "strategy": "hill-climb",
            "seed": rec.get("seed"), "symmetry": "none",
            "target_clues": None,
        })
    records = G.classify(records, "extreme")
    G.apply_index(records, weights)
    # Re-verificación individual de unicidad de los extreme finales.
    extreme = [r for r in records if r["yci"] >= 65.0]
    extreme.sort(key=lambda r: -r["yci"])
    for r in extreme:
        _, _, s = G.run_solver(r["puzzle"], ["--count"]) if hasattr(G, "run_solver") else (None, None)
        assert s == 1, (r["puzzle"], s)
    print(f"clasificados {len(records)}; extreme YCI>=65: {len(extreme)}")

    with open(os.path.join(HERE, "extreme.jsonl"), "w") as f:
        for r in extreme:
            f.write(json.dumps(r) + "\n")
    if extreme:
        keys = [k for k in extreme[0] if k != "components"]
        with open(os.path.join(HERE, "extreme.csv"), "w", newline="") as f:
            w = csv.DictWriter(f, fieldnames=keys, extrasaction="ignore")
            w.writeheader()
            w.writerows(extreme)
    with open(os.path.join(HERE, "splits", "yttem-extreme.txt"), "w") as f:
        for r in extreme:
            f.write(r["puzzle"] + "\n")

    # top375 propio actualizado: piloto + extreme por YCI.
    top_path = os.path.join(HERE, "splits", "yttem-top375.txt")
    pilot_top = os.path.join(HERE, "splits", "yttem-top375-pilot.txt")
    if not os.path.exists(pilot_top):
        with open(top_path) as f:
            old = f.read()
        with open(pilot_top, "w") as f:
            f.write(old)
    everyone = pilot + extreme
    everyone.sort(key=lambda r: -r["yci"])
    with open(top_path, "w") as f:
        for r in everyone[:375]:
            f.write(r["puzzle"] + "\n")

    def stats(rs, key):
        xs = sorted(r[key] for r in rs)
        if not xs:
            return None
        return {"n": len(xs), "min": xs[0], "median": xs[len(xs) // 2],
                "p90": xs[int(len(xs) * 0.9)], "max": xs[-1],
                "mean": round(sum(xs) / len(xs), 1)}

    summary = {
        "archive_candidates": len(cand),
        "classified": len(records),
        "extreme_yci_ge_65": len(extreme),
        "extreme_yci": stats(extreme, "yci"),
        "extreme_guesses_champ": stats(extreme, "guesses_champ"),
        "extreme_guesses_logic": stats(extreme, "guesses_logic"),
        "extreme_clues": stats(extreme, "clues"),
        "all_candidates_guesses_champ": stats(records, "guesses_champ"),
        "weights": weights,
    }
    with open(os.path.join(HERE, "extreme_summary.json"), "w") as f:
        json.dump(summary, f, indent=1)
    print(json.dumps(summary, indent=1))


if __name__ == "__main__":
    main()
