#!/usr/bin/env python3
"""Find the bits of the logic blocks', I/O blocks' and part's options.

    XACT_TREE=... python3 -I derive/solve_blocks.py PART

Every design configures most logic blocks and I/O blocks, each at random,
with the connections whose bits depend on the block's configuration: an I/O
block's T, IK and OK.  Each choice made is a feature, such as "EE.X=QX",
and the bits are found and held to every bitstream as solve_pips.py
does.  A function's equation is a random table, so that its 16 bits are
16 features, each numbered by the inputs it is for: bit 0 of the number
is input A, then the second, third and fourth inputs.

The options of the whole part, and the crystal oscillator's, are few,
and are built one at a time.

Writes PART.blocks.json: "bits", {feature: [bit, ...]}.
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

SEED = 4268
DESIGNS = 240
# How often a block is left as it is when blank, so that no bit differs in
# nearly every design.
IDLE = 0.4
DESIGNS_PER_SESSION = 30
TABLE_BITS = 16
PADS = range(1, 97)
BLOCKS = dies.LETTERS[:12]
# A table's second and third inputs.  MakeBits writes QY then QX as QX
# then QY, so that pair is not offered.
MIDDLE_INPUTS = [("B", "C"), ("B", "QX"), ("B", "QY"), ("QX", "C"), ("QY", "C"), ("QX", "QY")]
CLOCK_LINES = ("row.A.local.10", "row.A.local.11", "col.M.local.6", "col.M.local.7",
               "row.M.local.6", "row.M.local.7", "col.A.local.12", "col.A.local.13")
# MakeBits options: name -> (its flag, the design it needs).
OPTIONS = {"input=CMOS": "-c", "done-pullup=off": "-p", "readback=disable": "-r0", "readback=once": "-r1",
           "done=after": "-xa", "reset=before": "-yb"}
OSCILLATOR = {"oscillator=enable": "-s1", "oscillator=div2": "-s2"}


def equation(name, variables, table):
    """NAME's table as a sum of products over VARIABLES, the first the
    least significant."""
    terms = ["*".join(("" if index >> i & 1 else "~") + variable for i, variable in enumerate(variables))
             for index, on in enumerate(table) if on]
    return f"Equate {name} = " + "+".join(f"({term})" for term in terms)


def depends_on_all(table):
    """Whether a table of 2^n bits depends on each of its n inputs: MakeBits
    drops an input a function ignores."""
    return all(any(table[index] != table[index ^ 1 << place] for index in range(len(table)))
               for place in range(len(table).bit_length() - 1))


class Maker:
    def __init__(self, part):
        self.part = part
        self.random = random.Random(SEED)
        self.die, _ = dies.load(part)
        self.pips = collections.defaultdict(list)
        for pip in self.die.places:
            for end in pip.split(":"):
                if re.match(r"PAD\d+\.(T|IK|OK)$", end):
                    self.pips[end].append(pip)

    def logic_block(self, tile):
        """A random logic block: (records, features)."""
        pick = self.random.choice
        base = pick(("FG", "FG", "F", "FGM"))
        features, tables = set(), {}

        def random_table():
            while not depends_on_all(table := [pick((0, 1)) for _ in range(TABLE_BITS)]):
                pass
            return table

        for function in "FG":
            # Mode F's equation has one choice of inputs for both tables.
            if function == "F" or base != "F":
                middle, last = pick(MIDDLE_INPUTS), pick("DE")
            if base == "F":
                last = "D"
            tables[function] = ("A", *middle, last), random_table()
            for slot, name in enumerate(tables[function][0][1:], 1):
                features.add(f"{tile}.{function}{slot}={name}")
            features |= {f"{tile}.{function}[{i}]" for i, on in enumerate(tables[function][1]) if on}
        (f_inputs, f_table), (g_inputs, g_table) = tables["F"], tables["G"]
        if base == "F":
            config = f"F:{':'.join(f_inputs)}:E"
            equations = [equation("F", (*f_inputs, "E"), f_table + g_table)]
        else:
            config = f"F:{':'.join(f_inputs)} G:{':'.join(g_inputs)}"
            equations = [equation("F", f_inputs, f_table), equation("G", g_inputs, g_table)]
        x, y = pick(("F", "QX")), pick(("G", "QY"))
        dx, dy = pick(("DI", "F", "G")), pick(("DI", "F", "G"))
        invert, enable, reset = pick((0, 1)), pick((0, 1)), pick((0, 1))
        features |= {f"{tile}.X={x}", f"{tile}.Y={y}", f"{tile}.DX={dx}", f"{tile}.DY={dy}",
                     f"{tile}.mode={'FG' if base == 'FG' else 'merged'}"}
        features |= {f"{tile}.{name}" for name, on in (("K=NOT", invert), ("EC", enable), ("RD", reset)) if on}
        merged = {"FG": {}, "F": {"G": "F"}, "FGM": {"F": "M", "G": "M"}}[base]
        records = [f"Editblk {tile}", f"Base {base}",
                   f"Config X:{merged.get(x, x)} Y:{merged.get(y, y)} {config} "
                   f"DX:{merged.get(dx, dx)} DY:{merged.get(dy, dy)} CLK:K{':NOT' if invert else ''} "
                   f"RSTDIR:{'RD' if reset else ''} ENCLK:{'EC' if enable else ''}", *equations, "Endblk"]
        if base != "FG":
            # With one result, a flip-flop's F and G are one choice to XACT,
            # which it writes as F.
            features -= {f"{tile}.DX={dx}", f"{tile}.DY={dy}"}
            features |= {f"{tile}.DX={dx if dx == 'DI' else 'F'}", f"{tile}.DY={dy if dy == 'DI' else 'F'}"}
        return records, features

    def io_block(self, pad, senses):
        """A random I/O block: (records, features, connections)."""
        pick = self.random.choice
        features, connections = set(), []
        output, use_t = pick((None, "O", "OQ")), pick((0, 1))
        registered = pick((None, "FF", "LATCH"))
        into, out, tri = [], [], []

        def clock(pin):
            pip = pick(self.pips[f"{pad}.{pin}"])
            connections.append(pip)
            line = next(end for end in pip.split(":") if dies.is_line(end))
            features.add(pip)
            if senses[line]:
                features.add(f"{line}=NOT")
            return senses[line]

        if registered:
            into += ["IQ", registered]
            # A line's sense is that of its flip-flops; a latch is open on
            # the other level.
            if clock("IK") != (registered == "LATCH"):
                into.append("IKNOT")
            features.add(f"{pad}.input={registered}")
        else:
            into.append("I")
        if output:
            out.append(output)
            features.add(f"{pad}.output={output}")
            for option in ("NOT", "FAST"):
                if pick((0, 1)):
                    out.append(option)
                    features.add(f"{pad}.output={option}")
            if output == "OQ" and clock("OK"):
                out.append("OKNOT")
            if use_t:
                tri.append("T")
                connections.append(pick(self.pips[f"{pad}.T"]))
                features |= {f"{pad}.enable=T", connections[-1]}
                if pick((0, 1)):
                    tri.append("NOT")
                    features.add(f"{pad}.enable=NOT")
            else:
                features.add(f"{pad}.enable=on")
        elif pick((0, 1)):
            into.append("PULLUP")
        else:
            features.add(f"{pad}.pullup=off")
        records = [f"Editblk {pad}", "Base IO",
                   f"Config IN:{':'.join(into)} OUT:{':'.join(out)} TRI:{':'.join(tri)}", "Endblk"]
        return records, features, connections

    def design(self):
        senses = {line: self.random.choice((0, 1)) for line in CLOCK_LINES}
        blocks, features, connections = [], set(), []
        for row in BLOCKS:
            for column in BLOCKS:
                if self.random.random() < IDLE:
                    continue
                records, chosen = self.logic_block(row + column)
                blocks += records
                features |= chosen
        for number in PADS:
            if self.random.random() < IDLE:
                continue
            records, chosen, pips = self.io_block(f"PAD{number}", senses)
            blocks += records
            features |= chosen
            connections += pips
        pins = sorted({end for pip in connections for end in pip.split(":") if not dies.is_line(end)})
        body = [*xact.records("Addnet", "N", pins), *xact.records("NProgram", "N", connections), *blocks]
        return xact.lca(self.part, body, max_line=xact.LINE_LIMIT), features


def changed_by(part, name, tests, blank):
    """The bits that differ for each (design, flag)."""
    found = {}
    for index, (label, body, flag) in enumerate(tests):
        bitstream, output = xact.makebits(f"{name}-{part}-{index}", [xact.lca(part, body)], flag)[0]
        if bitstream is None:
            raise SystemExit(f"{label}: {output}")
        found[label] = xact.differences(blank, xact.data_bits(bitstream))
    return found


def main():
    part = sys.argv[1]
    maker = Maker(part)
    designs = [maker.design() for _ in range(DESIGNS)]
    built = xact.makebits(f"blocks-{part}", [xact.lca(part, []), *(text for text, _ in designs)],
                          per_session=DESIGNS_PER_SESSION)
    blank = xact.data_bits(built[0][0])
    results = []
    for (_, features), (bitstream, output) in zip(designs, built[1:]):
        if bitstream is None:
            raise SystemExit(output[-2000:])
        if refusal := re.search(r".*(?:No such option|can't be|not programmable).*", output):
            raise SystemExit(refusal[0])
        results.append((features, xact.differences(blank, xact.data_bits(bitstream))))
    bits, unexplained = grouptest.solve(results)
    print(f"{part}: {len(results)} bitstreams, {len(bits)} features, {unexplained} bits unexplained")

    options = changed_by(part, "option", [(name, [], flag) for name, flag in OPTIONS.items()], blank)
    oscillator = [pip for pip in maker.die.places if "OSC.O" in pip.split(":")]
    tests = {}
    for pip in oscillator:
        pins = " ".join(end for end in pip.split(":") if not dies.is_line(end))
        for name, flag in OSCILLATOR.items():
            tests[pip, name] = [f"Addnet N {pins}", f"NProgram N {pip}"], flag
    found = changed_by(part, "oscillator", [(label, *test) for label, test in tests.items()], blank)
    for name in OSCILLATOR:
        options[name] = frozenset.intersection(*(found[pip, name] for pip in oscillator))
    for pip in oscillator:
        ways = {found[pip, name] - options[name] for name in OSCILLATOR}
        if len(ways) != 1:
            raise SystemExit(f"{pip} differs with the oscillator's option")
        bits[pip] = ways.pop()
    bits.update(options)
    result = {"bits": {feature: sorted(found) for feature, found in sorted(bits.items())}}
    (xact.WORK / f"{part}.blocks.json").write_text(json.dumps(result, indent=0))


if __name__ == "__main__":
    main()
