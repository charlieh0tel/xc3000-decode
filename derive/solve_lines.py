#!/usr/bin/env python3
"""Find the bits of the connections between two lines, each way.

    XACT_TREE=... python3 -I derive/solve_lines.py PART

Such a connection may be a buffer that drives one way or the other, and
MakeBits takes the way from the net's source, so each net here has one
source: a block's output joined to one of the connection's two lines, by
way of other lines if none reaches it.  Every connection is programmed
from each side, REPEATS times, each time among other nets that share no
line with it, and the bits are found and held to every bitstream as
solve_pips.py does.  The bits of the connections to pins are solve_pips.py's.
XDelay's delays for a load on the far side say
whether the connection carries the signal that way.

Reads PART.places.json; writes PART.lines.json: "bits", {connection:
{node driven from: [bit, ...]}}, and "carries", {connection: {node
driven from: [whether the load was routed]}}.
"""

import collections
import json
import pathlib
import random
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import die as dies  # noqa: E402
import grouptest  # noqa: E402
import xact  # noqa: E402

SEED = 42
REPEATS = 6
NETS_PER_DESIGN = 60
DESIGNS_PER_SESSION = 12
# Not OSC.O, which gives no bitstream without the oscillator's option.
SOURCE = re.compile(r"^([A-L][A-L]\.[XY]|PAD\d+\.[IQ]|TBUF\..*\.O|[GA]CLK\.O)$")
# Not an I/O block's IK, which inverts its clock line unless the block is
# configured, nor a 3-state buffer's inputs: their multiplexers' bits are
# also those of the connections beside them.
LOAD = re.compile(r"^([A-L][A-L]\.(A|B|C|D|E|DI|EC|K|RD)|PAD\d+\.(O|T|OK)|[GA]CLK\.I)$")
DIRECTION = re.compile(r"(.*?)(-[ls])?$", re.IGNORECASE)
SWITCH_PIN = re.compile(r"^([A-M]{2})\.20\.1\.(\d+)$")
MAX_PATH = 5


def ends(pip):
    return pip.split(":")


def pin_of(pip):
    return next(end for end in ends(pip) if not dies.is_line(end))


class Lines:
    def __init__(self, part):
        self.part = part
        self.die, listing = dies.load(part)
        self.random = random.Random(SEED)
        self.crossings = [pip for pip in self.die.places if all(map(dies.is_line, ends(pip)))]
        self.is_crossing = set(self.crossings)
        self.names = {frozenset(ends(pip)): pip for pip in self.die.places}
        self.sources, self.loads = collections.defaultdict(list), collections.defaultdict(list)
        self.next = collections.defaultdict(list)
        for pip in self.die.places:
            first, second = self.die.nodes(pip)
            if pip in self.crossings:
                self.next[first].append((second, pip))
                self.next[second].append((first, pip))
                continue
            for node, pin in ((first, second), (second, first)):
                if SOURCE.match(pin):
                    self.sources[node].append(pip)
                elif LOAD.match(pin):
                    self.loads[node].append(pip)

        self.switches = [f"{tile}.20.1.{a}-{b}" for tile, pairs in listing["switches"].items() for a, b in pairs]
        for pip in self.switches:
            first, second = self.die.nodes(pip)
            self.next[first].append((second, pip))
            self.next[second].append((first, pip))

    def touched(self, net):
        """The lines and pins a net is on, whichever segments they are."""
        return {node.split("/")[0] for pip in net for node in self.die.nodes(pip)}

    def path(self, node, avoid, pins=None):
        """Connections from a block's output to NODE, never by the nodes
        AVOID; or from any of PINS, {node: connections to pins}."""
        pins = self.sources if pins is None else pins
        paths = [(node, [])]
        seen = {node, *avoid}
        for _ in range(MAX_PATH):
            found = [(at, steps) for at, steps in paths if pins.get(at)]
            if found:
                at, steps = self.random.choice(found)
                return [self.random.choice(pins[at]), *reversed(steps)]
            grown = []
            for at, steps in paths:
                for other, pip in self.next[at]:
                    if other not in seen and not other.startswith("mux."):
                        seen.add(other)
                        grown.append((other, [*steps, pip]))
            paths = grown
        return None

    def test(self, pip, source, far):
        """One net: a source to one node, the connection, a load past it."""
        path = self.path(source, {far})
        if path is None:
            return None
        used = self.touched([*path, pip])
        if source.startswith("mux."):
            return None
        after, reached = [], far
        if far.startswith("mux."):
            # The multiplexer's output, then its line.
            clock = far.removeprefix("mux.")
            after, reached = [next(out for out, line in dies.CLOCK_OUTPUTS.items() if line == clock)], clock
        loads = [load for load in self.loads.get(reached, []) if pin_of(load) not in used]
        return [*path, pip, *after, *([self.random.choice(loads)] if loads else [])]

    def tests(self):
        """(connection, node it is driven from, net's connections)."""
        for pip in self.crossings:
            first, second = self.die.nodes(pip)
            if first.startswith("mux.") or second.startswith("mux."):
                first, second = (second, first) if first.startswith("mux.") else (first, second)
                sides = [(first, second)] if pip not in dies.CLOCK_OUTPUTS else []
            else:
                sides = [(first, second), (second, first)]
            for source, far in sides:
                for _ in range(REPEATS):
                    if net := self.test(pip, source, far):
                        yield pip, source, net
                    else:
                        print(f"no source reaches {source} for {pip}")
                        break

    def pack(self, tests):
        """Designs of nets that share no line and no pin."""
        designs, used = [], []
        self.random.shuffle(tests)
        for test in tests:
            touched = self.touched(test[2])
            for index in range(len(designs) + 1):
                if index == len(designs):
                    designs.append([])
                    used.append(set())
                if len(designs[index]) < NETS_PER_DESIGN and not used[index] & touched:
                    designs[index].append(test)
                    used[index] |= touched
                    break
        return designs

    def text(self, design):
        body = []
        for number, (_, _, net) in enumerate(design):
            direct = [pip for pip in net if not dies.SWITCH.match(pip)]
            pins = sorted({end for pip in direct for end in ends(pip) if not dies.is_line(end)})
            switches = [f"{match[1]}.20.1.{match[2]} {match[1]}.20.1.{match[3]}"
                        for match in map(dies.SWITCH.match, net) if match]
            body += [*xact.records("Addnet", f"N{number}", pins), *xact.records("NProgram", f"N{number}", direct),
                     *(xact.records("NProgram", f"N{number}", switches) if switches else [])]
        return xact.lca(self.part, body)

    def name(self, word):
        """Our name for a connection as MakeBits writes it."""
        if dies.SWITCH.match(word):
            return word
        base = DIRECTION.match(word)[1]
        return self.names[frozenset(end if dies.is_line(end) else end.upper() for end in ends(base))]

    def ways(self, net):
        """A net's connections, those of two lines each with the node the
        signal comes from: the net is a path from its source."""
        at, found = None, []
        for pip in net:
            first, second = self.die.nodes(pip)
            if at is None:
                at = second if SOURCE.match(first) else first
                found.append((pip, None))
                continue
            found.append((pip, at if pip in self.is_crossing else None))
            at = second if at == first else first
        return found


def nets_of(text, count):
    """Each net's connections and its loads' delays from a written design."""
    kept, delays = [[] for _ in range(count)], [{} for _ in range(count)]
    for line in text.splitlines():
        words = line.split()
        if words and words[0] == "NProgram":
            found, words = kept[int(words[1][1:])], iter(words[2:])
            for word in words:
                if match := SWITCH_PIN.match(word):
                    pins = sorted((int(match[2]), int(SWITCH_PIN.match(next(words))[2])))
                    found.append(f"{match[1]}.20.1.{pins[0]}-{pins[1]}")
                else:
                    found.append(word)
        elif words and words[0] == "Netdelay":
            delays[int(words[1][1:])].update(zip(words[2::2], map(float, words[3::2])))
    return kept, delays


def main():
    part = sys.argv[1]
    lines = Lines(part)
    designs = lines.pack(list(lines.tests()))
    print(f"{part}: {sum(map(len, designs))} nets in {len(designs)} designs", flush=True)
    texts = [xact.lca(part, []), *map(lines.text, designs)]
    built = xact.makebits(f"lines-{part}", texts, "-w", per_session=DESIGNS_PER_SESSION)
    blank = xact.data_bits(built[0][0])
    results = []
    failed = 0
    for index, design in enumerate(designs, 1):
        bitstream, output = built[index]
        if bitstream is None:
            failed += 1
            print(f"design {index}: no bitstream: {output.strip().splitlines()[-1]}")
            continue
        text = next((xact.WORK / f"lines-{part}").glob(f"*/D{index}.LCA")).read_text(encoding="latin-1")
        kept, _ = nets_of(text, len(design))
        programmed = set()
        for (pip, source, net), words in zip(design, kept):
            named = set(map(lines.name, words))
            if missing := set(net) - named:
                print(f"{pip} from {source}: dropped {sorted(missing)}")
            programmed |= {way for way in lines.ways(net) if way[0] in named}
        results.append((programmed, xact.differences(blank, xact.data_bits(bitstream))))
    alone = json.loads((xact.WORK / f"{part}.bits.json").read_text())["bits"]
    bits, unexplained = grouptest.solve(results, {(pip, None): bits for pip, bits in alone.items()})
    print(f"{part}: {len(results)} bitstreams, {failed} failed, {unexplained} bits unexplained")

    carries = collections.defaultdict(dict)
    timed = xact.xdelay(f"lines-delay-{part}", texts[1:], per_session=DESIGNS_PER_SESSION)
    for design, text in zip(designs, timed):
        _, delays = nets_of(text, len(design))
        for (pip, source, net), loads in zip(design, delays):
            if len(loads) == 1:
                carries[pip].setdefault(source, set()).add(min(loads.values()) >= 0)
    by_pip = collections.defaultdict(dict)
    for (pip, source), found in bits.items():
        if source is not None:
            by_pip[pip][source] = sorted(found)
    result = {"bits": {pip: by_pip[pip] for pip in sorted(by_pip)},
              "carries": {pip: {node: sorted(found) for node, found in carries[pip].items()}
                          for pip in sorted(carries)}}
    (xact.WORK / f"{part}.lines.json").write_text(json.dumps(result, indent=0))


if __name__ == "__main__":
    main()
