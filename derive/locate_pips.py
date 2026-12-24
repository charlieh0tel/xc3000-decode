#!/usr/bin/env python3
"""Find each connection's place on the die, and which names are aliases.

    XACT_TREE=... python3 -I derive/locate_pips.py PART

A name is a place: LINE:LINE is where the two cross, and MakeBits takes
some names, such as row.L.local.5:col.L.long.4, for whatever connection
is there.  This programs each name alone on a net of its own and reads
the design MakeBits writes back (-w): "NProgram" gives the connection's
own name, "Program" its place, {xGy}.

MakeBits drops a connection of two lines unless its net reaches a pin, so
such a connection is offered with another, already placed, that joins one
of its lines to a pin: the nearest on each side.  Which of those keep it
also shows how far a line reaches before a switch matrix cuts it: the
evidence check_segments.py checks the decoder's segments against.

Reads PART.pips.json; writes PART.places.json: "places", {connection:
[x, y]}, "aliases", {name: [connections]}, and "reach", [line:line
connection, [x, y], the joining connection, whether it was kept].
"""

import collections
import json
import pathlib
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import xact  # noqa: E402

LINE = re.compile(r"^(row|col)\.")
PLACE = re.compile(r"\{(\d+)G(\d+)\}")
NETS_PER_DESIGN = 300
# The second pass's, for names the first lost to a neighboring net.
FEW_NETS = 30
DESIGNS_PER_SESSION = 14
# How many joins on each side a name is offered with when its second
# line's place is only estimated, and how many names a net of the last
# check takes and how often it is offered.
ALIAS_JOINS = 4
NAMES_PER_NET = 25
ROUNDS = 5
TOUCHED = re.compile(r"Fixing (?:shorted|unconnected) pin (\S+)")


def is_line(end):
    return bool(LINE.match(end))


def key(name):
    """A connection's name without its order, case and direction."""
    ends = re.sub(r"-[ls]$", "", name, flags=re.IGNORECASE).split(":")
    return frozenset(end if is_line(end) else end.upper() for end in ends)


class Run:
    """Designs of one net a test, no two tests sharing a line or a pin."""

    def __init__(self, part, name, tests, per_design):
        self.designs, used = [], []
        for test in tests:
            ends = {end for pip in test for end in pip.split(":")}
            for index in range(len(self.designs) + 1):
                if index == len(self.designs):
                    self.designs.append([])
                    used.append(set())
                if len(self.designs[index]) < per_design and not used[index] & ends:
                    self.designs[index].append(test)
                    used[index] |= ends
                    break
        texts = [self.text(part, tests_) for tests_ in self.designs]
        xact.makebits(name, texts, "-w", per_session=DESIGNS_PER_SESSION)
        self.kept = {}
        for index, tests_ in enumerate(self.designs):
            path = next((xact.WORK / name).glob(f"*/D{index}.LCA"))
            found = [([], []) for _ in tests_]
            for line in path.read_text(encoding="latin-1").splitlines():
                words = line.split()
                if words and words[0] in ("Program", "NProgram"):
                    found[int(words[1][1:])][words[0] == "NProgram"].extend(words[2:])
            self.kept.update(zip(tests_, found))

    @staticmethod
    def text(part, tests):
        body = []
        for number, test in enumerate(tests):
            pins = sorted({end for pip in test for end in pip.split(":") if not is_line(end)})
            body += [f"Addnet N{number} {' '.join(pins)}", f"NProgram N{number} {' '.join(test)}"]
        return xact.lca(part, body)


def place_crossings(places, kept_by_test):
    """The place of each connection of two lines kept with its join."""
    found = {}
    for (pip, join), (texts, kept) in kept_by_test.items():
        if len(kept) == 2 == len(texts) and any(key(word) == key(pip) for word in kept):
            here = {tuple(map(int, PLACE.match(text).groups())) for text in texts}
            found.setdefault(pip, set()).update(here - {tuple(places[join])})
    for pip, here in found.items():
        if len(here) != 1:
            raise SystemExit(f"{pip} is at {here}")
        places[pip] = list(here.pop())


def resolve(part, unplaced, joins, names):
    """What the remaining names program: each batch on one net, first of
    the pins it names and pins its lines reach, then of every pin
    MakeBits says the batch touches as well, until it keeps no more."""
    batches = [unplaced[i:i + NAMES_PER_NET] for i in range(0, len(unplaced), NAMES_PER_NET)]
    pins, extra = [], []
    for batch in batches:
        ends = {end for pip in batch for end in pip.split(":")}
        joined = {pip for end in ends for _, pip in sorted(joins.get(end, []))}
        extra.append(sorted(joined))
        pins.append({end for pip in [*batch, *joined] for end in pip.split(":") if not is_line(end)})
    found = {}
    for number in range(ROUNDS):
        texts = [xact.lca(part, [*xact.records("Addnet", "N", sorted(on_net)),
                                 *xact.records("NProgram", "N", batch + joined)])
                 for batch, joined, on_net in zip(batches, extra, pins)]
        results = xact.makebits(f"resolve-{part}-{number}", texts, "-w", per_session=DESIGNS_PER_SESSION)
        grown = 0
        for index, (_, output) in enumerate(results):
            touched = set(TOUCHED.findall(output)) - pins[index]
            grown += len(touched)
            pins[index] |= touched
        if not grown:
            break
    for index, (batch, joined) in enumerate(zip(batches, extra)):
        path = next((xact.WORK / f"resolve-{part}-{number}").glob(f"*/D{index}.LCA"))
        kept = [word for line in path.read_text(encoding="latin-1").splitlines()
                if line.startswith("NProgram") for word in line.split()[2:]]
        known = set(map(key, joined))
        unlisted = [word for word in kept if key(word) not in names]
        if unlisted:
            raise SystemExit(f"MakeBits names unlisted connections: {unlisted[:5]}")
        others = sorted({names[key(word)] for word in kept if key(word) not in known})
        found.update({name: others for name in batch})
    return found


def main():
    part = sys.argv[1]
    listing = json.loads((xact.WORK / f"{part}.pips.json").read_text())
    names = {key(name): name for name in listing["pips"]}
    crossings = [name for name in listing["pips"] if all(map(is_line, name.split(":")))]
    to_pins = [name for name in listing["pips"] if not all(map(is_line, name.split(":")))]
    places, aliases, lost = {}, {}, []

    def note(name, place, kept):
        if len(kept) != 1:
            lost.append(name)
        elif key(kept[0]) == key(name):
            places[name] = [int(number) for number in PLACE.match(place[0]).groups()]
        else:
            aliases[name] = [names[key(kept[0])]]

    for name, per_design in (("place", NETS_PER_DESIGN), ("place-again", FEW_NETS)):
        run = Run(part, f"{name}-{part}", [(pip,) for pip in to_pins], per_design)
        lost.clear()
        for (pip,), (place, kept) in run.kept.items():
            note(pip, place, kept)
        to_pins = list(lost)
        print(f"{part} {name}: {len(places)} placed, {len(aliases)} aliases, {len(lost)} lost", flush=True)

    # Each line runs at one x or one y.
    position, joins = {}, collections.defaultdict(list)
    for pip, (x, y) in places.items():
        for end in pip.split(":"):
            if is_line(end):
                along, across = (x, y) if end.startswith("row") else (y, x)
                if position.setdefault(end, across) != across:
                    raise SystemExit(f"{end} is at {position[end]} and {across}")
                joins[end].append((along, pip))

    def tests(pip, estimate):
        for line, other in (pip.split(":"), pip.split(":")[::-1]):
            at = estimate(other)
            if at is None:
                continue
            before = [join for join in sorted(joins[line]) if join[0] < at]
            after = [join for join in sorted(joins[line]) if join[0] > at]
            sides = before[-1:] + after[:1] if other in position else before[-ALIAS_JOINS:] + after[:ALIAS_JOINS]
            yield from ((pip, join) for _, join in sides)

    def estimate(line):
        """Where a line runs; an alias's line is beside its neighbors."""
        if line in position:
            return position[line]
        near = [at for name, at in position.items() if name[:6] == line[:6] and "local" in name]
        return (min(near) if line.startswith("col") else max(near)) if near else None

    wanted = [test for pip in crossings for test in tests(pip, estimate)]
    run = Run(part, f"cross-{part}", wanted, NETS_PER_DESIGN)
    kept_with = dict(run.kept)
    place_crossings(places, run.kept)
    reach = [[pip, places[pip], join, any(key(word) == key(pip) for word in kept)]
             for (pip, join), (_, kept) in kept_with.items() if pip in places]
    unplaced = [pip for pip in crossings if pip not in places] + lost
    print(f"{part} crossings: {len(crossings) - len(unplaced) + len(lost)} placed; "
          f"{len(unplaced)} names of no connection of their own", flush=True)

    aliases.update(resolve(part, unplaced, joins, names))
    # A connection the pairs above dropped, for a join that MakeBits has
    # it drive the wrong way: alone, with joins from each line's ends.
    missed = sorted({pip for pips in aliases.values() for pip in pips} - set(places))
    ends_ = [(pip, join) for pip in missed for line in pip.split(":")
             for _, join in {*sorted(joins[line])[:ALIAS_JOINS], *sorted(joins[line])[-ALIAS_JOINS:]}]
    run = Run(part, f"alone-{part}", ends_, 1)
    place_crossings(places, run.kept)
    reach += [[pip, places[pip], join, any(key(word) == key(pip) for word in kept)]
              for (pip, join), (_, kept) in run.kept.items() if pip in places]
    if unlisted := set(missed) - set(places):
        raise SystemExit(f"connections with no place: {sorted(unlisted)}")
    print(f"{part}: {len(places)} connections, {len(missed)} of them placed alone")
    unplaced = [pip for pip in unplaced if pip not in places]
    result = {"places": places, "aliases": aliases, "unplaced": unplaced, "reach": reach}
    (xact.WORK / f"{part}.places.json").write_text(json.dumps(result, indent=0))


if __name__ == "__main__":
    main()
