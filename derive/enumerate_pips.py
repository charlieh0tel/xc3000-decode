#!/usr/bin/env python3
"""List every programmable connection XACT accepts, for each part.

    XACT_TREE=... python3 -I derive/enumerate_pips.py PART

XACT prints no list of its connections, but MakeBits names each one it
does not know: "`row.A.local.1:LL.B' is not programmable."  So this
offers it every name the naming scheme can form, near and far enough to
be sure of the edges, and keeps those it does not refuse.  Writes
target/derive/PART.pips.json: "pips", LINE:LINE, LINE:PIN and PIN:PIN
names; "switches", the switch-matrix pin pairs; and "box_pins", the
LINE:LINE names that turn out to be another name for a switch-matrix
pin, which say which lines each side of a switch matrix is on.
"""

import itertools
import json
import pathlib
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import xact  # noqa: E402

LETTERS = "ABCDEFGHIJKLM"
BLOCKS = LETTERS[:12]
# More line numbers than any line name MakeBits accepts.
LOCALS, LONGS = 20, 9
CLB_PINS = ("A", "B", "C", "D", "E", "DI", "EC", "K", "RD", "X", "Y")
CLB_OUTPUTS = ("X", "Y")
IOB_PINS = ("I", "Q", "O", "T", "IK", "OK")
PADS = 100
# A block's pins are offered to the lines this many tiles around it.
REACH = 2
CANDIDATES_PER_DESIGN = 8000
SWITCH_PINS = 20
RECORDS_PER_DESIGN = 500
# A switch-matrix pin pair MakeBits does not know: it numbers the pins
# from 1 here, and from 0 in the names.
DIFFERENT_BOXES = re.compile(r"^Pins (\S+) and (\S+): On different magic boxes")
NOT_ALONE = "Missing magic box pin."
UNCONNECTABLE = re.compile(r"^Pin (\d+) and (\d+): Unconnectable")


def lines(kind, letters=LETTERS):
    return [f"{kind}.{letter}.{name}.{number}" for letter in letters
            for name, count in (("local", LOCALS), ("long", LONGS)) for number in range(count)]


def near(letter):
    index = LETTERS.index(letter)
    return LETTERS[max(0, index - REACH):index + REACH + 1]


def candidates():
    """Every name to offer, as FIRST:SECOND."""
    rows, columns = lines("row"), lines("col")
    yield from itertools.product(rows, columns)
    # Lines that run the same way, in the same channel or the next.
    for kind in ("row", "col"):
        for first, second in itertools.combinations(lines(kind), 2):
            if LETTERS.index(second[4]) - LETTERS.index(first[4]) <= 1:
                yield first, second
    for row, column in itertools.product(BLOCKS, BLOCKS):
        around = lines("row", near(row)) + lines("col", near(column))
        yield from itertools.product(around, (f"{row}{column}.{pin}" for pin in CLB_PINS))
    pads = [f"PAD{number}.{pin}" for number in range(1, PADS) for pin in IOB_PINS]
    edges = lines("row", "ABLM") + lines("col", "ABLM")
    yield from itertools.product(edges, pads)
    # A pad's lines off the edges: the Longlines and locals that reach it.
    middle = lines("row", BLOCKS[2:11]) + lines("col", BLOCKS[2:11])
    yield from itertools.product(middle, pads)
    special = [f"{name}.{pin}" for name in ("GCLK", "ACLK") for pin in ("I", "O")]
    special += ["TCLKIN.I", "BCLKIN.I", "OSC.I", "OSC.O"]
    special += [f"TBUF.{row}{column}.{number}.{pin}" for row in LETTERS for column in LETTERS
                for number in (1, 2) for pin in ("I", "T", "O")]
    special += [f"PU.{row}{column}.{number}.O" for row in LETTERS for column in LETTERS
                for number in (1, 2)]
    for name in special:
        block = re.match(r"(?:TBUF|PU)\.(.)(.)", name)
        around = lines("row", near(block[1])) + lines("col", near(block[2])) if block else rows + columns
        yield from ((line, name) for line in around)
    # Pin to pin: a block's outputs to its neighbors' inputs and the pads.
    blocks = list(itertools.product(range(12), range(12)))
    for (row, column), (row2, column2) in itertools.product(blocks, blocks):
        if abs(row - row2) <= REACH and abs(column - column2) <= REACH:
            for source, pin in itertools.product(CLB_OUTPUTS, CLB_PINS):
                yield (f"{BLOCKS[row]}{BLOCKS[column]}.{source}", f"{BLOCKS[row2]}{BLOCKS[column2]}.{pin}")
    for row, column in blocks:
        if row in (0, 11) or column in (0, 11):
            yield from itertools.product((f"{BLOCKS[row]}{BLOCKS[column]}.{pin}" for pin in CLB_PINS), pads)
    yield from itertools.product(special[:8], pads)
    yield from itertools.combinations(special[:8], 2)


def between_blocks():
    """Pins of blocks of different kinds, as the XC3042A joins some."""
    buffers = {f"{row}{column}": [f"TBUF.{row}{column}.{number}.{pin}" for number in (1, 2) for pin in "ITO"]
               for row in LETTERS for column in LETTERS}
    clocks = ["GCLK.I", "GCLK.O", "ACLK.I", "ACLK.O", "TCLKIN.I", "BCLKIN.I", "OSC.O"]
    blocks = {row + column: [f"{row}{column}.{pin}" for pin in CLB_PINS] for row in BLOCKS for column in BLOCKS}
    for (row, column), pins in blocks.items():
        for row2, column2 in itertools.product(near(row), near(column)):
            yield from itertools.product(pins, buffers[row2 + column2])
        yield from itertools.product(pins, clocks)
    pads = [f"PAD{number}.{pin}" for number in range(1, PADS) for pin in IOB_PINS]
    for tile, pins in buffers.items():
        if set(tile) & set("AM"):
            yield from itertools.product(pads, pins)
        yield from itertools.product(pins, clocks)


def offer(part, name, names):
    batches = [names[i:i + CANDIDATES_PER_DESIGN] for i in range(0, len(names), CANDIDATES_PER_DESIGN)]
    designs = [xact.lca(part, ["Addnet N AA.X", *xact.records("NProgram", "N", batch)]) for batch in batches]
    kept = []
    for batch, (_, output) in zip(batches, xact.makebits(f"{name}-{part}", designs, per_session=10)):
        refused = xact.refused(output)
        if not refused:
            raise SystemExit("a batch with no refusal: MakeBits did not read it")
        kept += [name for name in batch if name not in refused]
    return kept


def per_record(name, part, words):
    """MakeBits's messages on each NProgram record of one design's WORDS."""
    batches = [words[i:i + RECORDS_PER_DESIGN] for i in range(0, len(words), RECORDS_PER_DESIGN)]
    designs = [xact.lca(part, ["Addnet N AA.X", *(f"NProgram N {word}" for word in batch)]) for batch in batches]
    messages = {word: [] for word in words}
    for _, output in xact.makebits(f"{name}-{part}", designs, per_session=5):
        current = None
        for line in output.splitlines():
            if match := re.match(r"\S+ line \d+: NProgram N (.*)", line):
                current = match[1].strip()
            elif not line.strip():
                current = None
            elif current:
                messages[current].append(line)
    return messages


def box_pins(part, names):
    """The names that are switch-matrix pins, by the pin each is: alone
    in a record such a name lacks its second pin, and with a pin of
    another matrix MakeBits names both pins."""
    crossings = [name for name in names if len(re.findall(r"(?:row|col)\.", name)) == 2]
    alone = [name for name, lines_ in per_record("alone", part, crossings).items() if NOT_ALONE in lines_]
    found = {}
    for other in ("BB.20.1.0", "LL.20.1.0"):
        for word, lines_ in per_record(f"boxes-{other[:2]}", part, [f"{name} {other}" for name in alone]).items():
            for line in lines_:
                if match := DIFFERENT_BOXES.match(line):
                    pins = set(match.groups()) - {other}
                    found[word.split()[0]] = pins.pop()
    if missing := set(alone) - set(found):
        raise SystemExit(f"unnamed switch-matrix pins: {sorted(missing)[:5]}")
    return found


def switches(part):
    """The switch-matrix pairs, one tile a design, one pair a net."""
    pairs = list(itertools.combinations(range(SWITCH_PINS), 2))
    tiles = [f"{row}{column}" for row in LETTERS for column in LETTERS]
    designs = [xact.lca(part, [record for number, (a, b) in enumerate(pairs) for record in
                               (f"Addnet N{number} AA.X", f"NProgram N{number} {tile}.20.1.{a} {tile}.20.1.{b}")])
               for tile in tiles]
    found = {}
    for tile, (_, output) in zip(tiles, xact.makebits(f"switches-{part}", designs)):
        refused = set()
        for line in output.splitlines():
            if match := UNCONNECTABLE.match(line):
                refused.add(tuple(sorted((int(match[1]) - 1, int(match[2]) - 1))))
        # The matrices of the die's edges lack a side, those of its corners two.
        absent = {int(name.rsplit(".", 1)[1]) for name in xact.refused(output) if ".20.1." in name}
        found[tile] = [pair for pair in pairs if pair not in refused and not absent & set(pair)]
    return found


def main():
    part = sys.argv[1]
    pips = []
    for name, pairs in (("enumerate", candidates()), ("between", between_blocks())):
        names = [f"{first}:{second}" for first, second in pairs]
        found = offer(part, name, names)
        print(f"{part} {name}: {len(names)} candidates, {len(found)} taken", flush=True)
        pips += found
    aliases = box_pins(part, pips)
    boxes = switches(part)
    pips = [pip for pip in pips if pip not in aliases and len(set(pip.split(":"))) == 2]
    result = {"pips": sorted(pips), "switches": boxes, "box_pins": aliases}
    path = xact.WORK / f"{part}.pips.json"
    path.write_text(json.dumps(result, indent=0))
    print(f"{part}: {len(pips)} connections, {sum(map(len, boxes.values()))} switch pairs")


if __name__ == "__main__":
    main()
