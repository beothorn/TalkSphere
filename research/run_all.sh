#!/usr/bin/env bash
# Rerun every research simulation and rewrite its results file. Needs python3 with numpy only.
# Usage, from the repository root:  research/run_all.sh        (about 40 minutes on a 2015 laptop)
set -euo pipefail
cd "$(dirname "$0")"
for script in availability/sims/a*.py trust/sims/t*.py; do
  echo "== $script"
  python3 "$script" > /dev/null
done
echo "Results are in availability/results/ and trust/results/."
