#!/usr/bin/env python3
"""Build the test designs written by hand, derive/designs/NAME.lca, each
to test what one part of a design's configuration does.

    XACT_TREE=... python3 -I derive/build_written.py [NAME ...]

APR keeps each one's placement and routes its nets, and MakeBits builds
what it routed.  A design with no nets, or one that routes its own
(NProgram), is not given to APR, which swaps a block's pins, and writes a
mode F block of four inputs as mode FG.  Writes tests/designs/NAME.lca
and NAME.bit, as build_designs.py does.
"""

import pathlib
import re
import shutil
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import xact  # noqa: E402
from build_designs import DESIGNS, keep  # noqa: E402

WRITTEN = xact.HERE / "designs"


def main():
    names = sys.argv[1:] or sorted(path.stem for path in WRITTEN.glob("*.lca"))
    work = xact.WORK / "written"
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    commands, routed_by_apr = [], set()
    for name in names:
        dos = name.upper()
        text = (WRITTEN / f"{name}.lca").read_text()
        is_routed = "\nAddnet" not in text or "\nNProgram" in text
        source = work / f"{dos}{'R' if is_routed else ''}.LCA"
        source.write_bytes(text.replace("\n", "\r\n").encode("ascii"))
        if not is_routed:
            routed_by_apr.add(name)
            commands.append(f"apr -l -p -w -o {dos}A.OUT {dos}.LCA {dos}R.LCA")
        commands.append(f"makebits {dos}R.LCA > {dos}.MB")
    xact.session(work, commands)
    failed = []
    for name in names:
        dos = name.upper()
        built, report = work / f"{dos}R.BIT", work / f"{dos}A.OUT"
        unrouted = ["0"]
        if name in routed_by_apr:
            output = report.read_text(encoding="latin-1") if report.is_file() else ""
            unrouted = re.findall(r"There are (\d+) unrouted load pins", output)
        if not built.is_file() or unrouted[-1:] != ["0"]:
            failed.append(name)
            continue
        keep(work / f"{dos}R.LCA", built, DESIGNS / name)
        print(f"{name}: built")
    if failed:
        raise SystemExit(f"not built: {', '.join(failed)}; see {work}")


if __name__ == "__main__":
    main()
