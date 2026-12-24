#!/usr/bin/env python3
"""Hold die.py's segments to XDelay.

    XACT_TREE=... python3 -I derive/check_segments.py PART

die.py says where each line is cut, from the connections' places.  XDelay
says whether a load is routed from its net's source, so three kinds of
net say whether die.py is right:

- "within": a source on a segment and a load at each other place on it,
  all of which must be routed;
- "across": a source that reaches a segment and a load that the next
  segment of its line reaches, which must not be;
- "switch": a source and a load either side of each switch-matrix pair,
  with the pair programmed, which must be routed.

A segment with no source or load of its own is reached by way of others.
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
# How often another way from a source and to a load is tried for.
ATTEMPTS = 20


def main():
    part = sys.argv[1]
    lines = Lines(part)
    segments = {node for node in [*lines.sources, *lines.loads] if dies.is_line(node.split("/")[0])}
    tests, lacking = [], collections.Counter()

    def nodes(net):
        return {node for pip in net for node in lines.die.nodes(pip)}

    def test(kind, first, second, between=()):
        """Adds the net of a source that reaches FIRST and a load that
        SECOND reaches."""
        for near, far in ((first, second), (second, first)):
            for _ in range(ATTEMPTS):
                source = lines.path(near, {far})
                load = lines.path(far, {near, *(nodes(source) if source else ())}, lines.loads)
                # The two halves meet only at the test's own connection.
                if source and load and not nodes(source) & nodes(load):
                    tests.append((kind, None, [*source, *between, *reversed(load)]))
                    return
        lacking[kind] += 1

    for node in sorted(segments):
        sources, loads = lines.sources.get(node), lines.loads.get(node)
        if sources and loads:
            free = {pin_of(load): load for load in loads if pin_of(load) != pin_of(sources[0])}
            if free:
                tests.append(("within", None, [sources[0], *free.values()]))
        line, _, index = node.partition("/")
        other = f"{line}/{int(index) + 1}" if index else None
        if other in segments:
            test("across", node, other)
    for pip in lines.switches:
        test("switch", *lines.die.nodes(pip), [pip])

    designs = lines.pack(tests)
    timed = xact.xdelay(f"segments-{part}", list(map(lines.text, designs)), per_session=DESIGNS_PER_SESSION)
    counts, wrong = collections.Counter(), 0
    for design, text in zip(designs, timed):
        _, delays = nets_of(text, len(design))
        for (kind, _, net), loads in zip(design, delays):
            counts[kind] += 1
            # XDelay gives no delays at all for a net with nothing routed.
            routed = bool(loads) and all(delay >= 0 for delay in loads.values())
            if routed != (kind != "across"):
                wrong += 1
                print(f"{kind}: {net}: {loads}")
    print(f"{part}: {dict(counts)} nets, {wrong} not as die.py says; no net to be had for {dict(lacking)}")
    (xact.WORK / f"{part}.segments.json").write_text(json.dumps({"checked": counts, "lacking": lacking}, indent=0))
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
