#!/usr/bin/env python3
"""Have XACT build a decoded design again, and compare the bitstreams.

    XACT_TREE=... python3 -I derive/rebuild.py DESIGN.json DESIGN.bit ...

Writes the decode as an LCA file, block by block and connection by
connection, has MakeBits build it, and prints every bit of the frames
that differs from the bitstream it was decoded from.  A net decoded
wrong, or lost, would be bits that differ.  None may, but for a function
XACT writes another way: it has one order for QX and QY, and chooses anew
an input the function ignores.  Such a function must be the same one, and
is counted.  Exits with 1 on any other difference.
"""

import json
import pathlib
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import xact  # noqa: E402

LINE = re.compile(r"^(row|col|mux)\.")
SWITCH = re.compile(r"^([A-M]{2}\.20\.1)\.(\d+)-(\d+)$")
# The die-edge clock lines, each driven by one thing.
CLOCK_LINES = {f"{kind}.{letter}.local.{number}" for kind, letter, numbers in
               (("row", "A", (10, 11)), ("col", "M", (6, 7)), ("row", "M", (6, 7)), ("col", "A", (12, 13)))
               for number in numbers}
PARTS = {"XC3042": "XC3042", "XC3042A/XC3142A": "XC3042A"}
FLAGS = {("input", "CMOS"): "-c", ("done-pullup", "off"): "-p", ("readback", "disable"): "-r0",
         ("readback", "once"): "-r1", ("done", "after"): "-xa", ("reset", "before"): "-yb",
         ("oscillator", "enable"): "-s1", ("oscillator", "div2"): "-s2"}
# A bit of a function's table, or of the choice of one of its inputs.
FUNCTION = re.compile(r"^([A-L][A-L]\.[FG])(\[\d+\]|[123])$")
TABLE_BITS = 16
SIGNALS = ("A", "B", "C", "D", "E", "QX", "QY")


class Table:
    """What the rebuild needs of tables/PART.txt."""

    def __init__(self, part):
        self.bits, self.defaults, self.elements, self.targets = {}, [], {}, {}
        for line in (xact.TABLES / f"{part.lower()}.txt").read_text().splitlines():
            kind, *words = line.split()
            if kind == "fixed" or (kind == "wire" and words[3] == "-"):
                self.defaults.append(words[:3])
            if kind in ("wire", "pass") and words[3] != "-":
                self.elements.setdefault(words[2], set()).update(words[:2])
                if kind == "wire" and not LINE.match(words[1]) or words[1].startswith("mux.") or words[1] in CLOCK_LINES:
                    self.targets.setdefault(words[2], words[1])
            if kind == "set":
                self.bits[words[0], words[1]] = {place(word) for word in words[2:] if word != "-"}
        self.functions = {}
        for (element, _), bits in self.bits.items():
            if match := FUNCTION.match(element):
                self.functions.setdefault(match[1], set()).update(bits)

    def function(self, name, on):
        """The value of a function, F or G of a tile, for every value of
        the signals it could have."""
        table = [self.bits[f"{name}[{index}]", "on"] <= on for index in range(TABLE_BITS)]
        inputs = ["A"]
        for slot in "123":
            choices = {value: bits for (element, value), bits in self.bits.items() if element == name + slot}
            chosen = set().union(*choices.values()) & on
            inputs.append(next(value for value, bits in choices.items() if bits == chosen))
        places = [SIGNALS.index(name) for name in inputs]
        return [table[sum((value >> place & 1) << i for i, place in enumerate(places))]
                for value in range(1 << len(SIGNALS))]


def place(text):
    frame, position = map(int, text.split("."))
    return frame * xact.FRAME_BITS + position


def equation(name, table, inputs):
    """A table in hexadecimal as the sum of every product that is one."""
    terms = ["*".join(("" if index >> i & 1 else "~") + variable for i, variable in enumerate(inputs))
             for index in range(1 << len(inputs)) if table >> index & 1]
    return f"Equate {name} = " + ("+".join(f"({term})" for term in terms) or "0")


def logic_block(tile, block, takes):
    """A logic block; TAKES says whether a flip-flop's source is not the
    default."""
    mode, inputs = block["mode"], block["lutInputs"]
    f, g = (int(block["lut"][name], 16) for name in "FG")
    if mode == "F":
        records = [equation("F", f | g << 16, [*inputs["F"], "E"])]
        config = f"F:{':'.join(inputs['F'])}:E"
    else:
        records = [equation(name, table, inputs[name]) for name, table in (("F", f), ("G", g))]
        config = f"F:{':'.join(inputs['F'])} G:{':'.join(inputs['G'])}"
    clock = "K:NOT" if block["clockInvert"] else "K"
    # What an unused flip-flop takes, if its bits say so.
    data = [block["data"][name] if block["flipFlops"][name] or takes(name) else "" for name in "XY"]
    return [f"Editblk {tile}", f"Base {mode}",
            f"Config X:{block['outputs']['X']} Y:{block['outputs']['Y']} {config} "
            f"DX:{data[0]} DY:{data[1]} CLK:{clock} "
            f"RSTDIR:{'RD' if block['directReset'] else ''} ENCLK:{'EC' if block['enableClock'] else ''}",
            *records, "Endblk"]


def io_block(pad, block, clocked, inverted):
    """An I/O block; CLOCKED gives the clock line on its IK and OK, and
    INVERTED whether a line is."""
    into, out, tri = [], [], []
    output = block["output"]
    is_latch = block["input"]["storage"] == "latch"
    if block["pullup"]:
        into.append("PULLUP")
    into.append("I")
    if clocked.get("IK") or block["input"]["registered"]:
        into += ["IQ", "LATCH" if is_latch else "FF"]
        # XACT names a latch's sense the other way about from a flip-flop's.
        if inverted(clocked.get("IK")) != is_latch:
            into.append("IKNOT")
    if output["enabled"]:
        out.append("OQ" if output["registered"] else "O")
        out += [option for option, on in (("NOT", output["invert"]), ("FAST", output["fast"])) if on]
        if output["threeState"]:
            tri = ["T", *(["NOT"] if output["threeStateInvert"] else [])]
    if clocked.get("OK") and inverted(clocked["OK"]):
        out.append("OKNOT")
    return [f"Editblk {pad}", "Base IO", f"Config IN:{':'.join(into)} OUT:{':'.join(out)} TRI:{':'.join(tri)}",
            "Endblk"]


def nets(design, table):
    """(pins, connections) for everything joined, with the connections that
    are always there or a multiplexer's default."""
    unloaded = {}
    for output in design["unloaded"]:
        unloaded.setdefault(tuple(output["connections"]), (set(output["tied"]), set()))[1].add(output["pin"])
    groups = [({*net["sources"], *net["destinations"], *net["tied"]}, net["connections"]) for net in design["nets"]]
    groups += [(tied | sources, connections) for connections, (tied, sources) in unloaded.items()]
    groups += [(set(note["pins"]), note["connections"]) for note in design["undriven"]]
    # What another connection drives does not take its default.
    driven = {table.targets[name] for _, connections in groups for name in connections if name in table.targets}
    for pins, connections in groups:
        nodes = pins | {node for name in connections for node in table.elements[name]}
        connections, grown = list(connections), True
        while grown:
            grown = False
            for first, second, name in table.defaults:
                if first not in nodes or name in connections or second in driven:
                    continue
                # A clock multiplexer's default is on only if the multiplexer is.
                is_on = not second.startswith("mux.") or second in nodes
                if second in pins or (LINE.match(second) and is_on):
                    connections.append(name)
                    grown = grown or second not in nodes
                    nodes.add(second)
        yield pins, connections


def lca(design, table, on):
    """The design's LCA text, and its part."""
    part = PARTS[design["part"]]
    body, clocked = [], {}
    for number, (pins, connections) in enumerate(nets(design, table)):
        pairs = [match for match in map(SWITCH.match, connections) if match]
        direct = [name for name in connections if not SWITCH.match(name)]
        for name in direct:
            line, _, pin = name.partition(":")
            if match := re.match(r"(PAD\d+)\.([IO]K)$", pin):
                clocked.setdefault(match[1], {})[match[2]] = line
        body += xact.records("Addnet", f"N{number}", sorted(pins))
        if direct:
            body += xact.records("NProgram", f"N{number}", direct)
        if pairs:
            body += xact.records("NProgram", f"N{number}",
                                 [f"{match[1]}.{match[2]} {match[1]}.{match[3]}" for match in pairs])

    def inverted(line):
        return bool(line) and table.bits[f"{line}.not", "on"] <= on

    for tile, block in design["clbs"].items():
        sources = {name: set().union(*(table.bits[f"{tile}.D{name}", source] for source in ("DI", "F", "G")))
                   for name in "XY"}
        body += logic_block(tile, block, lambda name, sources=sources: bool(sources[name] & on))
    # A pad the design does not use may have its clocks tied.
    unused = {"input": {"storage": "latch", "registered": False}, "output": {"enabled": False}, "pullup": True}
    for pad, block in {**dict.fromkeys(clocked, unused), **design["iobs"]}.items():
        body += io_block(pad, block, clocked.get(pad, {}), inverted)
    package = design["package"]
    return part, xact.lca(part, body, package=part.removeprefix("XC") + package, max_line=xact.LINE_LIMIT)


def main():
    failed = 0
    for json_path, bit_path in zip(sys.argv[1::2], sys.argv[2::2]):
        design = json.loads(pathlib.Path(json_path).read_text())
        original = pathlib.Path(bit_path).read_bytes()
        if design["header"]["bitOrder"].startswith("least"):
            original = bytes(int(f"{byte:08b}"[::-1], 2) for byte in original)
        part = PARTS[design["part"]]
        table = Table(part)
        name = f"rebuild-{pathlib.Path(json_path).stem}"
        blank = xact.data_bits(xact.makebits(f"{name}-blank", [xact.lca(part, [])])[0][0])
        wanted = xact.differences(blank, xact.data_bits(original))
        _, text = lca(design, table, wanted)
        flags = " ".join(FLAGS[option] for option in design["options"].items() if option in FLAGS)
        bitstream, output = xact.makebits(name, [text], f"-w {flags}")[0]
        if bitstream is None:
            print(f"{name}: no bitstream:\n{output[-1500:]}")
            failed += 1
            continue
        got = xact.differences(blank, xact.data_bits(bitstream))
        differ, same = got ^ wanted, 0
        for function, bits in table.functions.items():
            if differ & bits and table.function(function, got) == table.function(function, wanted):
                differ -= bits
                same += 1
        print(f"{name}: {len(wanted)} bits on; {len(differ)} differ, and {same} functions are written another way")
        if differ:
            failed += 1
            print(f"  missing: {' '.join(map(xact.show, sorted(differ & wanted)))}")
            print(f"  added: {' '.join(map(xact.show, sorted(differ - wanted)))}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
