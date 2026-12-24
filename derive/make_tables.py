#!/usr/bin/env python3
"""Write a part's table from what the other scripts found.

    python3 -I derive/make_tables.py PART

Writes tables/PART.txt.  Its records, each with the bits that are on when
it is, "-" for none:

    wire FROM TO NAME BITS    a one-way connection from a node to a node
    pass A B NAME BITS        a connection that carries either way
    fixed FROM TO NAME        a connection that is always there
    set ELEMENT VALUE BITS    an option of a block or of the part

and those that are not of the bitstream's choices:

    pad PAD PC84 PQ100 PG132  a pad's package pins, "-" if not bonded
    dedicated BUFFER PAD      the pad of a clock buffer's own input
    zero BIT ...              bits that are zero in the blank bitstream
    state BLOCK LATCH BIT     a readback bit
    unused BIT ...            bits that configure nothing

A connection's NAME is XACT's, but for a switch matrix's: TILE.20.1.A-B.
"""

import collections
import json
import pathlib
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import die as dies  # noqa: E402
import xact  # noqa: E402

PADS = 96
BITS_PER_LINE = 12
PACKAGES = ("PC84", "PQ100", "PG132")
# What drives a line, and what a line or another block drives.
OUTPUT = re.compile(r"^([A-L][A-L]\.[XY]|PAD\d+\.[IQ]|TBUF\..*\.O|PU\..*\.O|[GA]CLK\.O|OSC\.O|[TB]CLKIN\.I)$")
# TCLKIN's and BCLKIN's pins in the PC84 (data sheet, 7-67).
DEDICATED = {"GCLK": "P13", "ACLK": "P57"}
# The part's options as MakeBits leaves them.
OPTION_DEFAULTS = {"input": "TTL", "done-pullup": "on", "readback": "command", "done": "before",
                   "reset": "after", "oscillator": "disable"}
PAD_CONTROL = re.compile(r"^(PAD\d+)\.(pullup|enable)=(\w+)$")
PAD_FEATURE = re.compile(r"^(PAD\d+)\.(output|input)=(\w+)$")
CLOCK_SENSE = re.compile(r"^((?:row|col)\.[AM]\.local\.\d+)=NOT$")


def read(part, name):
    return json.loads((xact.WORK / f"{part}.{name}.json").read_text())


class Table:
    def __init__(self, part):
        self.die, listing = dies.load(part)
        self.records = {}
        connections, lines = read(part, "bits")["bits"], read(part, "lines")["bits"]
        blocks = read(part, "blocks")["bits"]
        for pip, bits in connections.items():
            if dies.SWITCH.match(pip):
                self.connection("pass", *self.die.nodes(pip), pip, bits)
            else:
                self.to_pin(pip, bits)
        for pip, ways in lines.items():
            self.between_lines(pip, ways)
        for feature, bits in blocks.items():
            self.block_feature(feature, bits, blocks)
        for element, value in OPTION_DEFAULTS.items():
            self.option(element, value, [])
        known = {name for _, _, _, name in (key for key in self.records if key[0] != "set")}
        switches = {f"{tile}.20.1.{a}-{b}" for tile, pairs in listing["switches"].items() for a, b in pairs}
        if missing := (set(self.die.places) | switches) - known:
            raise SystemExit(f"{len(missing)} connections with no record: {sorted(missing)[:5]}")

    def connection(self, kind, first, second, name, bits):
        if first.startswith("TBUF.") and not bits:
            kind = "fixed"
        self.records[kind, first, second, name] = frozenset(bits)

    def to_pin(self, pip, bits):
        first, second = self.die.nodes(pip)
        if OUTPUT.match(second) and not OUTPUT.match(first):
            first, second = second, first
        if not OUTPUT.match(first) and (dies.is_line(second.split("/")[0]) or OUTPUT.match(second)):
            first, second = second, first
        self.connection("wire", first, second, pip, bits)

    def between_lines(self, pip, ways):
        first, second = self.die.nodes(pip)
        if first in ways and second in ways and ways[first] == ways[second]:
            self.connection("pass", first, second, pip, ways[first])
            return
        for source, bits in ways.items():
            self.connection("wire", source, second if source == first else first, pip, bits)

    def option(self, element, value, bits):
        self.records["set", element, value, None] = frozenset(bits)

    def block_feature(self, feature, bits, blocks):
        if match := PAD_CONTROL.match(feature):
            pad, option, value = match.groups()
            if option == "enable" and value == "T":
                return
            if option == "enable" and value == "NOT":
                self.option(f"{pad}.T.not", "on", bits)
                return
            self.option(f"{pad}.control", {"on": "output", "off": "input"}[value], bits)
            self.option(f"{pad}.control", "pullup", [])
        elif match := PAD_FEATURE.match(feature):
            pad, option, value = match.groups()
            names = {"NOT": ("O.not", "on"), "FAST": ("fast", "on"), "O": ("O.register", "off"),
                     "OQ": ("O.register", "on"), "FF": ("input", "flip-flop"), "LATCH": ("input", "latch")}
            element, setting = names[value]
            self.option(f"{pad}.{element}", setting, bits)
        elif match := CLOCK_SENSE.match(feature):
            self.option(f"{match[1]}.not", "on", bits)
        elif ":" in feature:
            pad = next((end for end in feature.split(":") if re.match(r"PAD\d+\.T$", end)), None)
            enable = blocks[pad.replace(".T", ".enable=T")] if pad else []
            self.to_pin(feature, {*bits, *enable})
        elif "=" in feature:
            element, value = feature.split("=")
            if element.endswith(".K"):
                element, value = f"{element}.not", "on"
            self.option(element, value, bits)
        else:
            self.option(feature, "on", bits)

    def groups(self):
        """The records that share bits or a destination: one choice."""
        parent = {}

        def find(key):
            parent.setdefault(key, key)
            while parent[key] != key:
                parent[key] = parent[parent[key]]
                key = parent[key]
            return key

        for key, bits in self.records.items():
            for bit in bits:
                parent[find(("bit", bit))] = find(key)
        groups = collections.defaultdict(list)
        for key in self.records:
            groups[find(key)].append(key)
        return list(groups.values())

    def check_groups(self):
        """No two choices of one group look alike."""
        for group in self.groups():
            seen = {}
            for key in group:
                bits = self.records[key]
                if bits and bits in seen:
                    raise SystemExit(f"{key} and {seen[bits]} have the same bits")
                seen[bits] = key

    def check_tiles(self):
        """Every logic block's own bits are at the same places in its tile,
        so a bit one tile gained or lost by chance shows."""
        origin = {}
        for (kind, element, value, _), bits in self.records.items():
            if kind == "set" and element.endswith(".F[0]"):
                origin[element.split(".")[0]] = next(iter(bits))
        shapes = collections.defaultdict(lambda: collections.defaultdict(list))
        for (kind, first, second, name), bits in self.records.items():
            tile = re.match(r"([A-L][A-L])\.", first if kind == "set" else second)
            if not tile:
                continue
            base = divmod(origin[tile[1]], xact.FRAME_BITS)
            shape = frozenset((bit // xact.FRAME_BITS - base[0], bit % xact.FRAME_BITS - base[1]) for bit in bits)
            what = (first[3:], second) if kind == "set" else (self.relative(tile[1], name), second[3:])
            shapes[what][shape].append(name or first)
        odd = 0
        for what, found in shapes.items():
            usual = max(found.values(), key=len)
            for shape, names in found.items():
                if names is not usual:
                    odd += len(names)
                    print(f"{what}: {len(usual)} alike, not {names[:3]}: {sorted(shape)}")
        print(f"{len(shapes)} kinds of logic block record, {odd} records unlike their kind's others")

    @staticmethod
    def relative(tile, name):
        """A connection's name with rows and columns counted from TILE."""
        row, column = map(dies.LETTERS.index, tile)

        def end(text):
            if match := dies.LINE.match(text):
                kind, letter, line, number = match.groups()
                return f"{kind}{dies.LETTERS.index(letter) - (row if kind == 'row' else column)}.{line}{number}"
            if match := re.match(r"([A-L])([A-L])\.(\w+)$", text):
                return f"{dies.LETTERS.index(match[1]) - row},{dies.LETTERS.index(match[2]) - column}.{match[3]}"
            return re.sub(r"\d+", "", text)

        return ":".join(sorted(map(end, name.split(":"))))


def natural(text):
    return [int(word) if word.isdigit() else word for word in re.split(r"(\d+)", text)]


def main():
    part = sys.argv[1]
    table = Table(part)
    table.check_groups()
    table.check_tiles()
    account, pins = read(part, "account"), read(part, "pins")
    show = xact.show
    lines = [f"# The {part}'s configuration bits, written by derive/make_tables.py from XACT",
             "# 6.0.1's output.  That script says what each record is."]
    for pad in (f"PAD{number}" for number in range(1, PADS + 1)):
        lines.append(" ".join(["pad", pad, *(pins[package][pad] or "-" for package in PACKAGES)]))
    pads = {pin: pad for pad, pin in pins["PC84"].items() if pin}
    lines += [f"dedicated {buffer} {pads[pin]}" for buffer, pin in DEDICATED.items()]
    records = []
    for (kind, first, second, name), bits in table.records.items():
        words = [kind, first, second, *([name] if name else [])]
        if kind != "fixed":
            words += [show(bit) for bit in sorted(bits)] or ["-"]
        records.append(" ".join(words))
    lines += sorted(records, key=natural)
    lines += [f"state {block} {latch} {show(int(bit))}" for bit, (block, latch) in
              sorted(account["state"].items(), key=lambda item: int(item[0]))]
    # MakeBits's mask leaves out four bits of the part's options.
    owned = set().union(*table.records.values())
    unused = [bit for bit in account["unused"] if bit not in owned]
    for kind, bits in (("zero", account["blank"]), ("unused", unused)):
        lines += [" ".join([kind, *map(show, bits[start:start + BITS_PER_LINE])])
                  for start in range(0, len(bits), BITS_PER_LINE)]
    path = xact.TABLES / f"{part.lower()}.txt"
    path.write_text("\n".join(lines) + "\n")

    framing = {bit for bit in range(xact.FRAMES * xact.FRAME_BITS)
               if bit % xact.FRAME_BITS == 0 or bit % xact.FRAME_BITS >= xact.FRAME_BITS - xact.STOP_BITS}
    unknown = set(range(xact.FRAMES * xact.FRAME_BITS)) - owned - framing - set(unused) \
        - {int(bit) for bit in account["state"]}
    print(f"{part}: {len(table.records)} records own {len(owned)} bits; {len(framing)} framing, "
          f"{len(account['state'])} readback, {len(unused)} unused, {len(unknown)} unknown:")
    print(" ".join(map(show, sorted(unknown))))


if __name__ == "__main__":
    main()
