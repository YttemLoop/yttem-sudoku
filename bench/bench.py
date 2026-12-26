#!/usr/bin/env python3
"""Interleaved benchmark harness for sudoku solvers (black-box).

Each solver is a shell command template with {dataset} and {repeat}
placeholders; it must read puzzles from the dataset file (81-char
lines, '#' comments allowed) and print solutions to stdout when
{print} is present in the template (replaced by the solver's print
flag via --print-flag name=flag), plus a summary line on stderr of
the form: puzzles=N solved=N guesses=N time=Ts rate=R/s ...

For external solvers that do not emit that summary, wrap them so the
wrapper emits it, or use --external-timing to time the process from
outside (wall + CPU via resource usage of children) and count
solutions from stdout.

Rounds are interleaved across solvers (rotating order) to neutralise
machine drift / CPU quota. Reports median rate, IQR, wall and CPU.
"""
import argparse, json, os, re, resource, statistics, subprocess, sys, time

SUMMARY = re.compile(
    r"puzzles=(\d+) solved=(\d+) guesses=(-?\d+) time=([\d.]+)s rate=([\d.]+)/s"
    r"(?: us_per=[\d.]+ guesses_per=([\d.]+))?")

def load_puzzles(path):
    out = []
    for line in open(path):
        line = line.strip()
        if len(line) == 81 and all(c.isdigit() or c == '.' for c in line):
            out.append(line)
    return out

def validate(puzzles, solutions):
    """Independent validator: givens respected, 27 units are 1..9."""
    if len(solutions) != len(puzzles):
        return f"count {len(solutions)} != {len(puzzles)}"
    units = ([[r*9+c for c in range(9)] for r in range(9)] +
             [[r*9+c for r in range(9)] for c in range(9)] +
             [[(br*3+dr)*9 + bc*3+dc for dr in range(3) for dc in range(3)]
              for br in range(3) for bc in range(3)])
    for p, s in zip(puzzles, solutions):
        if len(s) != 81 or not s.isdigit():
            return f"bad solution line: {s[:40]!r}"
        for g, v in zip(p, s):
            if g not in '0.' and g != v:
                return "given violated"
        for u in units:
            if sorted(s[i] for i in u) != list('123456789'):
                return "unit not a permutation"
    return None

def run_once(cmd, dataset_bytes):
    t0 = time.perf_counter()
    ru0 = resource.getrusage(resource.RUSAGE_CHILDREN)
    proc = subprocess.run(cmd, shell=True, input=dataset_bytes,
                          capture_output=True)
    wall = time.perf_counter() - t0
    ru1 = resource.getrusage(resource.RUSAGE_CHILDREN)
    cpu = (ru1.ru_utime + ru1.ru_stime) - (ru0.ru_utime + ru0.ru_stime)
    return proc, wall, cpu

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--dataset', required=True)
    ap.add_argument('--repeat', type=int, default=20)
    ap.add_argument('--rounds', type=int, default=9)
    ap.add_argument('--warmup', type=int, default=1)
    ap.add_argument('--solver', action='append', required=True,
                    help='name=command template; {repeat} {print} substituted; '
                         'dataset is fed on stdin')
    ap.add_argument('--print-flag', action='append', default=[],
                    help='name=flag substituted for {print} in verify run')
    ap.add_argument('--json', default='')
    args = ap.parse_args()

    puzzles = load_puzzles(args.dataset)
    data = ('\n'.join(puzzles) + '\n').encode()
    solvers = []
    for s in args.solver:
        name, cmd = s.split('=', 1)
        solvers.append((name, cmd))
    print_flags = dict(s.split('=', 1) for s in args.print_flag)

    # Verification pass (solutions + independent validator).
    verify = {}
    for name, cmd in solvers:
        flag = print_flags.get(name, '')
        c = cmd.replace('{repeat}', '1').replace('{print}', flag)
        proc, wall, cpu = run_once(c, data)
        sols = [l.strip() for l in proc.stdout.decode(errors='replace').splitlines()
                if len(l.strip()) == 81]
        err = validate(puzzles, sols) if flag else 'no print flag: not verified'
        verify[name] = {'solutions': len(sols), 'error': err,
                        'returncode': proc.returncode}
        print(f"[verify] {name}: {len(sols)} solutions, error={err}, rc={proc.returncode}")

    results = {name: [] for name, _ in solvers}
    for rnd in range(args.warmup + args.rounds):
        order = solvers[rnd % len(solvers):] + solvers[:rnd % len(solvers)]
        for name, cmd in order:
            c = cmd.replace('{repeat}', str(args.repeat)).replace('{print}', '')
            proc, wall, cpu = run_once(c, data)
            m = SUMMARY.search(proc.stderr.decode(errors='replace'))
            total = len(puzzles) * args.repeat
            if m:
                rate = float(m.group(5)); guesses = int(m.group(3))
                solved = int(m.group(2))
                gpp = float(m.group(6)) if m.group(6) else None
            else:  # external timing fallback
                rate = total / wall; guesses = -1; solved = -1; gpp = None
            if rnd >= args.warmup:
                results[name].append({'rate': rate, 'wall': wall, 'cpu': cpu,
                                      'guesses_per': gpp if gpp is not None else (guesses / total if guesses >= 0 else None),
                                      'solved': solved})
    summary = {}
    for name, _ in solvers:
        rates = sorted(r['rate'] for r in results[name])
        med = statistics.median(rates)
        q1 = rates[len(rates)//4]; q3 = rates[(3*len(rates))//4]
        summary[name] = {
            'median_rate': med, 'iqr': [q1, q3], 'min': rates[0], 'max': rates[-1],
            'guesses_per': results[name][0]['guesses_per'],
            'median_wall': statistics.median(r['wall'] for r in results[name]),
            'median_cpu': statistics.median(r['cpu'] for r in results[name]),
            'verify': verify[name], 'rounds': results[name],
        }
        g = summary[name]['guesses_per']
        print(f"{name}: median {med:,.0f}/s  IQR [{q1:,.0f}, {q3:,.0f}]  "
              f"guesses/puzzle {g if g is None else round(g,2)}  "
              f"wall {summary[name]['median_wall']:.3f}s cpu {summary[name]['median_cpu']:.3f}s")
    if args.json:
        with open(args.json, 'w') as f:
            json.dump({'dataset': args.dataset, 'puzzles': len(puzzles),
                       'repeat': args.repeat, 'rounds': args.rounds,
                       'solvers': summary}, f, indent=1)
    return 0

if __name__ == '__main__':
    sys.exit(main())
