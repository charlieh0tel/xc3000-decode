#!/usr/bin/env python3
"""Hold die.py's segments to XDelay.

    XACT_TREE=... python3 -I derive/check_segments.py PART

die.py says where each line is cut, from the connections' places.  XDelay
says whether a load is routed from its net's source, so three kinds of
net say whether die.py is right:

- "within": a source on a segment and a load at each other place on it,
  all of which must be routed;
- "across": a source on a segment and loads on the next one of its line,
  none of which may be;
- "switch": a source and a load on the segments each switch-matrix pair
  joins, with the pair programmed, which must be routed.

Exits with 1 on any that is not so.  Writes PART.segments.json: the
count of each kind.
"""

import collections
import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import die as dies  # noqa: E402
import xact  # noqa: E402
from solve_lines import Lines, nets_of, pin_of  # noqa: E402

DESIGNS_PER_SESSION = 20
# The loads offered past a cut.
LOADS_ACROSS = 3


def main():
    part = sys.argv[1]
    lines = Lines(part)
    segments = {node for node in [*lines.sources, *lines.loads] if dies.is_line(node.split("/")[0])}
    tests, lacking = [], collections.Counter()

    def test(kind, sources, loads, between=()):
        """Adds the net of the first source and load on different pins."""
        for source in sources:
            free = {pin_of(load): load for load in loads if pin_of(load) != pin_of(source)}
            if free:
                tests.append((kind, None, [source, *between, *free.values()]))
                return
        lacking[kind] += 1

    for node in sorted(segments):
        if lines.loads.get(node):
            test("within", lines.sources.get(node, ()), lines.loads[node])
        line, _, index = node.partition("/")
        if index:
            other = f"{line}/{int(index) + 1}"
            if other in segments:
                for near, far in ((node, other), (other, node)):
                    if lines.sources.get(near) and lines.loads.get(far):
                        test("across", lines.sources[near], lines.loads[far][:LOADS_ACROSS])
                        break
                else:
                    lacking["across"] += 1
    for pip in lines.switches:
        first, second = lines.die.nodes(pip)
        for near, far in ((first, second), (second, first)):
            if lines.sources.get(near) and lines.loads.get(far):
                test("switch", lines.sources[near], lines.loads[far][:1], [pip])
                break
        else:
            lacking["switch"] += 1

    designs = lines.pack(tests)
    timed = xact.xdelay(f"segments-{part}", list(map(lines.text, designs)), per_session=DESIGNS_PER_SESSION)
    counts, wrong = collections.Counter(), 0
    for design, text in zip(designs, timed):
        _, delays = nets_of(text, len(design))
        for (kind, _, net), loads in zip(design, delays):
            counts[kind] += 1
            wanted = kind != "across"
            if not loads or any((delay >= 0) != wanted for delay in loads.values()):
                wrong += 1
                print(f"{kind}: {net}: {loads}")
    print(f"{part}: {dict(counts)} nets, {wrong} not as die.py says; no net to be had for {dict(lacking)}")
    (xact.WORK / f"{part}.segments.json").write_text(json.dumps({"checked": counts, "lacking": lacking}, indent=0))
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
