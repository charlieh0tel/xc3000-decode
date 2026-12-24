#!/usr/bin/env python3
"""Find each connection's configuration bits by group testing.

    XACT_TREE=... python3 -I derive/solve_pips.py PART

Reads enumerate_pips.py's and locate_pips.py's lists.  Each design
programs a random choice of connections, all on one net: at most one
into any pin or any line that MakeBits drives through a multiplexer, and
any number of the rest.  MakeBits's own rewritten
design (-w) says which connections it kept, so a connection it dropped
is not counted.  It never drops a switch-matrix pair, and does not list
one that reaches no pin, so those count as chosen.  A connection's bits are those that
differ from the blank bitstream in every design that kept it.  The
result is accepted only when, in every design, the bits of the
connections kept are exactly the bits that differ.

A design with two connections on one multiplexer gets no bitstream, and
MakeBits names the connections and the multiplexer: those are recorded
as a group, and later designs take one of each group.

The connections between two lines are solve_lines.py's.

Writes target/derive/PART.bits.json: {connection: [bit, ...]}, a bit
being frame * 108 + position, and "groups", the multiplexers MakeBits
named.
"""

import collections
import json
import pathlib
import random
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import grouptest  # noqa: E402
import xact  # noqa: E402

SEED = 3042
DESIGNS_PER_ROUND = 160
MAX_ROUNDS = 60
# Every connection is kept by at least this many bitstreams.
COVERAGE = 10
# Connections chosen for a design: at 450 MakeBits often stops, without a
# word, while it times the net.
CHOSEN = 200
# Block inputs: one connection each.
INPUT_PIN = re.compile(r"\.(A|B|C|D|E|DI|EC|K|RD|O|T|IK|OK)$|^[GA]CLK\.I$|^TBUF.*\.[IT]$")
PULL_UP_OR_BUFFER = re.compile(r"^(TBUF|PU|[GA]CLK)\..*O$")
LINE = re.compile(r"^(row|col)\.")
# Connections whose bits depend on the block's configuration, or that
# give no bitstream without an option: solve_blocks.py finds those.
WITH_ITS_BLOCK = re.compile(r"^PAD\d+\.(T|IK|OK)$|^OSC\.O$")
SWITCH = re.compile(r"^([A-M]{2})\.20\.1\.(\d+)$")
MUX_ERROR = re.compile(r"Error programming bit \d+ mux \d+, \d+ pips:\s*$")
MUX_PIP = re.compile(r"^\s*\d+\s+\d+: (\S+)")


def ends(pip):
    return pip.split(":")


def input_pin(pip):
    """The block input a connection drives, or None."""
    for end in ends(pip):
        if INPUT_PIN.search(end) and not PULL_UP_OR_BUFFER.match(end):
            return end
    return None


def switch_name(tile, a, b):
    return f"{tile}.20.1.{min(a, b)}-{max(a, b)}"


class Groups:
    """Sets of connections of which a design takes one."""

    def __init__(self, pips):
        self.parent = {pip: pip for pip in pips}
        self.shared = set()

    def find(self, pip):
        while self.parent[pip] != pip:
            self.parent[pip] = self.parent[self.parent[pip]]
            pip = self.parent[pip]
        return pip

    def join(self, pips):
        first, *rest = pips
        self.shared.add(first)
        for pip in rest:
            self.shared.add(pip)
            self.parent[self.find(pip)] = self.find(first)

    def lists(self):
        members = collections.defaultdict(list)
        for pip in self.parent:
            members[self.find(pip)].append(pip)
        return list(members.values())


def design(part, chosen, extra=()):
    """One net of every chosen connection and the pins they touch."""
    pins = {end for pip in chosen if ":" in pip for end in ends(pip) if not LINE.match(end)}
    pairs = [pip.rsplit(".", 1) for pip in chosen if ":" not in pip]
    switches = [" ".join(f"{tile}.{pin}" for pin in pair.split("-")) for tile, pair in pairs]
    return xact.lca(part, [*extra, *xact.records("Addnet", "N", sorted(pins) or ["AA.X"]),
                           *xact.records("NProgram", "N", [pip for pip in chosen if ":" in pip]),
                           *xact.records("NProgram", "N", switches)])


def kept(text):
    """The connections a design MakeBits rewrote programs."""
    found = set()
    for line in text.splitlines():
        words = line.split()
        if not words or words[0] != "NProgram":
            continue
        words = iter(words[2:])
        for word in words:
            if match := SWITCH.match(word):
                other = SWITCH.match(next(words))
                found.add(switch_name(match[1], int(match[2]), int(other[2])))
            else:
                found.add(word)
    return found


def multiplexers(output):
    """The connection lists of MakeBits's multiplexer errors."""
    lists, current = [], None
    for line in output.splitlines():
        if MUX_ERROR.search(line):
            current = []
            lists.append(current)
        elif current is not None and (match := MUX_PIP.match(line)):
            current.append(match[1])
        else:
            current = None
    return lists


class Solver:
    def __init__(self, part, listing, located):
        self.part = part
        self.random = random.Random(SEED)
        self.names = {}
        for pip in located["places"]:
            self.names[frozenset(ends(pip))] = pip
        self.features = [pip for pip in self.names.values() if not all(map(LINE.match, ends(pip)))
                         and not any(map(WITH_ITS_BLOCK.match, ends(pip)))]
        for tile, pairs in listing["switches"].items():
            self.features += [switch_name(tile, a, b) for a, b in pairs]
        self.groups = Groups(self.features)
        by_input = collections.defaultdict(list)
        for pip in self.features:
            if ":" in pip and input_pin(pip):
                by_input[input_pin(pip)].append(pip)
        for pips in by_input.values():
            self.groups.join(pips)
        self.seen = collections.Counter()
        self.results = []
        self.blank = None

    def canonical(self, word):
        """Our name for a connection as MakeBits spells it."""
        if ":" not in word:
            return word
        name = self.names.get(frozenset(self.spelling(end) for end in ends(word)))
        if name is None:
            raise SystemExit(f"MakeBits names an unlisted connection: {word}")
        return name

    @staticmethod
    def spelling(end):
        return end.upper() if not LINE.match(end) else end

    def choose(self):
        """A random set of connections, those kept least first."""
        order = sorted(self.features, key=lambda pip: (min(self.seen[pip], COVERAGE), self.random.random()))
        fresh = order[:CHOSEN * 4]
        self.random.shuffle(fresh)
        chosen, taken = [], set()
        for pip in fresh:
            if pip in self.groups.shared:
                group = self.groups.find(pip)
                if group in taken:
                    continue
                taken.add(group)
            chosen.append(pip)
            if len(chosen) >= CHOSEN:
                break
        return chosen

    def round(self, number):
        choices = [self.choose() for _ in range(DESIGNS_PER_ROUND)]
        designs = [xact.lca(self.part, [])] + [design(self.part, chosen) for chosen in choices]
        name = f"solve-{self.part}-{number:02d}"
        results = xact.makebits(name, designs, "-w", per_session=41)
        self.blank = xact.data_bits(results[0][0])
        built = 0
        for index, (bitstream, output) in enumerate(results[1:], 1):
            for pips in multiplexers(output):
                # The multiplexer's connections between lines are not here.
                names = sorted({self.canonical(pip) for pip in pips} & set(self.features))
                if len(names) > 1:
                    self.groups.join(names)
            if bitstream is None:
                continue
            built += 1
            text = next((xact.WORK / name).glob(f"*/D{index}.LCA")).read_text(encoding="latin-1")
            programmed = {self.canonical(word) for word in kept(text)}
            programmed |= {pip for pip in choices[index - 1] if ":" not in pip}
            changed = xact.differences(self.blank, xact.data_bits(bitstream))
            self.results.append((programmed, changed))
            self.seen.update(programmed)
        return built


def main():
    part = sys.argv[1]
    listing = json.loads((xact.WORK / f"{part}.pips.json").read_text())
    located = json.loads((xact.WORK / f"{part}.places.json").read_text())
    solver = Solver(part, listing, located)
    for number in range(MAX_ROUNDS):
        built = solver.round(number)
        few = [pip for pip in solver.features if solver.seen[pip] < COVERAGE]
        bits, unexplained = grouptest.solve(solver.results)
        print(f"{part} round {number}: {built} bitstreams, {len(few)} of {len(solver.features)} connections "
              f"kept under {COVERAGE} times; {unexplained} bits unexplained", flush=True)
        if not few:
            break
    result = {"bits": {pip: sorted(found) for pip, found in sorted(bits.items())},
              "groups": sorted(sorted(members) for members in solver.groups.lists() if len(members) > 1)}
    (xact.WORK / f"{part}.bits.json").write_text(json.dumps(result, indent=0))


if __name__ == "__main__":
    main()
