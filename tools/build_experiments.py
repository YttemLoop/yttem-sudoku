#!/usr/bin/env python3
"""Genera EXPERIMENTS.json y EXPERIMENTS.md: registro formal único de
experimentos de las fases 19-32.

Relaciona por fase: hipótesis, comando/script, semilla, datasets con
su hash SHA-256, versión/binario (flag de campeón reproducible),
ficheros de resultados, métricas clave extraídas de los JSON de
bench/ y decisión de aceptación o rechazo.

La parte curada (hipótesis, decisión, comando) vive en PHASES, en
este fichero, y resume README.md/PAPER.md; todo lo demás (ficheros de
resultados, métricas, hashes, semillas de generación) se extrae
automáticamente de bench/*.json y corpus/*_summary.json, así que el
manifiesto se regenera tras añadir resultados:

  python3 tools/build_experiments.py

Sin dependencias fuera de la stdlib. No modifica nada más.
"""
import glob, hashlib, json, os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# Parte curada: hipótesis, decisión y cómo reproducir cada fase.
# Las cifras completas están en README.md y PAPER.md; aquí solo la
# relación experimento -> evidencia -> decisión.
PHASES = {
    19: {
        "hypothesis": "Bajar guesses (orden de valores por frecuencia + MRV relajado ampliado) aumenta la velocidad.",
        "command": "./target/release/yttem-sudoku --v19 4 -r 40 < data/data/puzzles6_forum_hardest_1106",
        "champion_flag": None,
        "decision": "rechazado como defecto: guesses Forum 106,8->94,9 pero velocidad -0,3/-2,2%; queda tras --v19",
    },
    20: {
        "hypothesis": "Gatear la vía guesses y abaratar el nodo (cola-recursión, biv 0,75, bump 1,010) gana en Forum sin perder en Top1465.",
        "command": "./target/release/yttem-sudoku --v20 16384 --v20biv 75 --v20bump 1010 -r 40 < data/data/puzzles6_forum_hardest_1106",
        "champion_flag": "--v20champ",
        "decision": "aceptado: nuevo campeón (Forum +1,28/+1,29% en dos sesiones limpias, Top neutro)",
    },
    21: {
        "hypothesis": "Throughput por lotes: SIMD entre puzzles, interleaving escalar e init SWAR acercan a 100x separando métricas.",
        "command": "./target/release/yttem-sudoku -r 40 < data/data/puzzles3_magictour_top1465",
        "champion_flag": "--v22champ (incluye 21-22)",
        "decision": "aceptado parcial: init SWAR + parse stride integrados (Kaggle +28,6%); SIMD entre puzzles e interleaving rechazados en duros",
    },
    22: {
        "hypothesis": "El escaneo hidden itera dígitos muertos; iterar solo dígitos con cajas dirty abarata el nodo.",
        "command": "./target/release/yttem-sudoku -r 40 < data/data/puzzles3_magictour_top1465",
        "champion_flag": "--v22champ",
        "decision": "aceptado: nuevo campeón (+19% Top, +14% Forum en A/B bajo carga; guesses idénticos)",
    },
    23: {
        "hypothesis": "Mismo patrón en naked singles (sin bucle de dígitos muertos) y selección con reúso de agregados.",
        "command": "./target/release/yttem-sudoku -r 40 < data/data/puzzles3_magictour_top1465",
        "champion_flag": None,
        "decision": "aceptado: campeón ~99-101k/s Top, ~13,7k/s Forum en sesión limpia",
    },
    24: {
        "hypothesis": "El prototipo SIMD entre puzzles integrado como --batch gana throughput en fáciles y ráfaga.",
        "command": "./target/release/yttem-sudoku --batch -j 4 < corpus/splits/yttem-easy.txt",
        "champion_flag": None,
        "decision": "aceptado opt-in: --batch (Kaggle 2,50M/s -j 4 ráfaga); defecto sigue escalar",
    },
    25: {
        "hypothesis": "Fáciles lite64, gate de guesses en régimen adversarial y --spec especulativo mejoran cada métrica por separado.",
        "command": "./target/release/yttem-sudoku -r 40 < data/data/puzzles6_forum_hardest_1106",
        "champion_flag": None,
        "decision": "aceptado: nuevo campeón (guesses Forum 105,4->99,1); --spec opt-in",
    },
    26: {
        "hypothesis": "Queda alguna palanca algorítmica >2% repetible en esta arquitectura.",
        "command": "python3 bench/bench.py --rounds 15 --solver 'yttem=./target/release/yttem-sudoku -r {repeat} {print}' --print-flag 'yttem=--print' --repeat 40 --dataset data/data/puzzles3_magictour_top1465",
        "champion_flag": None,
        "decision": "rechazado: techo demostrado; medición final de la noche sin cambios de defecto",
    },
    27: {
        "hypothesis": "LTO thin + codegen-units=16 gana a LTO fat en el binario integrado.",
        "command": "cargo build --release  # perfil en Cargo.toml",
        "champion_flag": None,
        "decision": "aceptado: perfil de compilación actual (Top +2,3-3,3%, Forum +2,7-3,0%)",
    },
    28: {
        "hypothesis": "El código de la noche (batch/spec/easy/gate) es correcto y publicable tras auditoría.",
        "command": "cargo test --release && python3 tools/certify.py",
        "champion_flag": "--v28champ",
        "decision": "aceptado: campeón fase 28 (103.972/s Top, 15.176/s Forum, 2,00x/2,61x tdoku misma sesión)",
    },
    29: {
        "hypothesis": "Loop adversarial: los tableros extreme propios explotan el orden de valores por etiqueta de dígito; fail-first en régimen adversarial lo cierra.",
        "command": "python3 corpus/extreme_f29.py --seed 20261230",
        "champion_flag": "--v29champ",
        "decision": "aceptado: nuevo campeón (extreme entrenamiento 1,92x, reserva 1,81x, neutros en ruido)",
    },
    30: {
        "hypothesis": "Adversarios frescos contra la 29 explotan el peso del grado en el score de selección.",
        "command": "python3 corpus/extreme_f30.py --seed 20261234",
        "champion_flag": "--v30champ",
        "decision": "aceptado: nuevo campeón (entrenamiento 3,25x, reserva 2,92x, guesses 38,7->9,7)",
    },
    31: {
        "hypothesis": "Adversarios frescos contra la 30 invierten el fail-first de la 29; un sub-régimen con orden inverso lo cierra.",
        "command": "python3 corpus/extreme_f31.py --mode pure --seed 20261239",
        "champion_flag": "--v31champ",
        "decision": "aceptado: nuevo campeón (entrenamiento 1,75x, reserva 2,02x, neutros en ruido, dual -5% declarado)",
    },
    32: {
        "hypothesis": "Adversarios contra la 31 explotan ambos lados del umbral; un régimen alt por rasgos raíz baratos lo cierra.",
        "command": "python3 corpus/extreme_f32.py --mode pure --seed 20261245",
        "champion_flag": "(defecto; --v31champ reproduce la 31)",
        "decision": "aceptado: campeón actual (entrenamiento 1,48x, reserva 1,41x, neutros <=1%; extreme 4,17x la fase 28)",
    },
}


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def rel(path):
    return os.path.relpath(path, ROOT)


def bench_metrics(path):
    """Métricas clave de un JSON de bench.py, sin las rondas crudas."""
    try:
        d = json.load(open(path))
    except Exception:
        return None
    if not isinstance(d, dict) or "solvers" not in d:
        return {"keys": sorted(d)[:8]} if isinstance(d, dict) else None
    solvers = {}
    for name, s in d["solvers"].items():
        if isinstance(s, dict):
            solvers[name] = {k: s[k] for k in
                             ("median_rate", "guesses_per")
                             if k in s}
    return {"dataset": d.get("dataset"), "puzzles": d.get("puzzles"),
            "rounds": d.get("rounds"), "solvers": solvers}


def main():
    datasets = {}
    for path in sorted(glob.glob(os.path.join(
            ROOT, "corpus", "splits", "*.txt"))):
        lines = [l.strip() for l in open(path) if len(l.strip()) == 81]
        datasets[rel(path)] = {"puzzles": len(lines),
                               "sha256": sha256(path)}

    phases = []
    for phase in sorted(PHASES):
        entry = {"phase": phase, **PHASES[phase]}
        results = []
        for path in sorted(glob.glob(os.path.join(
                ROOT, "bench", f"fase{phase}*.json"))):
            results.append({"file": rel(path),
                            "sha256": sha256(path),
                            "metrics": bench_metrics(path)})
        entry["result_files"] = results
        summary = os.path.join(ROOT, "corpus",
                               f"extreme_f{phase}_summary.json")
        if os.path.exists(summary):
            d = json.load(open(summary))
            entry["generation"] = d.get("generation")
            entry["improvement"] = d.get("improvement")
            entry["summary_file"] = rel(summary)
        phases.append(entry)

    manifest = {
        "generated_by": "tools/build_experiments.py",
        "note": ("Registro formal de experimentos fases 19-32. "
                 "Hipótesis/decisión curadas en el generador; "
                 "métricas, hashes y semillas extraídos de bench/ "
                 "y corpus/. Regenerar tras añadir resultados."),
        "datasets": datasets,
        "phases": phases,
    }
    with open(os.path.join(ROOT, "EXPERIMENTS.json"), "w") as f:
        json.dump(manifest, f, indent=1, ensure_ascii=False)
        f.write("\n")

    lines = ["# Registro de experimentos (fases 19-32)", "",
             "Manifiesto generado por `tools/build_experiments.py`; "
             "la versión máquina es `EXPERIMENTS.json` (hashes "
             "SHA-256 de datasets y resultados, métricas por solver).",
             ""]
    for e in phases:
        lines += [f"## Fase {e['phase']}", "",
                  f"- **Hipótesis:** {e['hypothesis']}",
                  f"- **Comando:** `{e['command']}`",
                  f"- **Versión reproducible:** {e['champion_flag'] or 'sin flag propio (ver README)'}",
                  f"- **Decisión:** {e['decision']}"]
        if e.get("generation"):
            runs = e["generation"].get("runs", [])
            seeds = [r.get("seed") for r in runs if isinstance(r, dict)]
            lines.append(f"- **Generación:** `{e['generation'].get('script')}`"
                         f" semillas {seeds} (detalle en `{e['summary_file']}`)")
        if e["result_files"]:
            lines.append(f"- **Resultados:** {len(e['result_files'])} JSON en `bench/`"
                         f" ({', '.join(os.path.basename(r['file']) for r in e['result_files'][:4])}"
                         f"{', …' if len(e['result_files']) > 4 else ''})")
        lines.append("")
    lines += ["## Datasets propios (hashes en EXPERIMENTS.json)", ""]
    for name, d in datasets.items():
        lines.append(f"- `{name}`: {d['puzzles']} puzzles, "
                     f"sha256 `{d['sha256'][:16]}…`")
    lines.append("")
    with open(os.path.join(ROOT, "EXPERIMENTS.md"), "w") as f:
        f.write("\n".join(lines))
    print(f"EXPERIMENTS.json/.md: {len(phases)} fases, "
          f"{sum(len(e['result_files']) for e in phases)} ficheros de "
          f"resultados, {len(datasets)} datasets")


if __name__ == "__main__":
    main()
