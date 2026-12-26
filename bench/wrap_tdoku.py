#!/usr/bin/env python3
"""Black-box wrapper around tdoku's run_benchmark / example solve.

Timing mode: runs `run_benchmark -r 0 -t SECS -w WARMUP -s tdoku DATASET`,
parses its table (puzzles/sec, guesses/puzzle) and re-emits the summary
format bench.py expects on stderr. The puzzle count is rate*SECS (tdoku
repeats the dataset internally until the target time), so guesses total
is derived, not exact; guesses/puzzle is tdoku's own figure.

Print mode (--print): runs the example `solve 1` binary on stdin and
prints only the solution field, for bench.py's independent validator.
"""
import argparse, re, subprocess, sys

ap = argparse.ArgumentParser()
ap.add_argument('--bin', required=True, help='run_benchmark binary')
ap.add_argument('--solve-bin', default='', help='example solve binary')
ap.add_argument('--dataset', default='')
ap.add_argument('--secs', type=float, default=3)
ap.add_argument('--warmup', type=float, default=1)
ap.add_argument('--print', action='store_true')
args = ap.parse_args()

if args.print:
    proc = subprocess.run([args.solve_bin, '1'], input=sys.stdin.buffer.read(),
                          capture_output=True)
    for line in proc.stdout.decode(errors='replace').splitlines():
        parts = line.strip().split(':')
        if len(parts) == 3 and len(parts[2]) == 81:
            print(parts[2])
    sys.exit(proc.returncode)

proc = subprocess.run([args.bin, '-r', '0', '-t', str(args.secs),
                       '-w', str(args.warmup), '-s', 'tdoku', args.dataset],
                      capture_output=True, text=True)
m = re.search(r'\|tdoku\s+\S+\|\s*([\d.]+)\s*\|\s*([\d.]+)\s*\|\s*[\d.]+%\s*\|\s*([\d.]+)\s*\|',
              proc.stdout)
if not m:
    sys.stderr.write(proc.stdout + proc.stderr)
    sys.exit(1)
rate, usec, gpp = float(m.group(1)), float(m.group(2)), float(m.group(3))
total = round(rate * args.secs)
guesses = round(gpp * total)
sys.stderr.write(
    f"puzzles={total} solved={total} guesses={guesses} "
    f"time={args.secs:.3f}s rate={rate}/s us_per={usec} guesses_per={gpp}\n")
