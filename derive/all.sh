#!/bin/sh
# Derive one part's table from XACT, from nothing: README.md.
#
#     XACT_TREE=... derive/all.sh XC3042
set -e
here=$(cd "$(dirname "$0")" && pwd)
for script in enumerate_pips locate_pips check_segments solve_pips solve_lines solve_blocks account pins make_tables; do
    python3 -I "$here/$script.py" "$1"
done
