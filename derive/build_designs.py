#!/usr/bin/env python3
"""Build test designs: random logic that XACT's APR places the pins of and
routes, and MakeBits builds.

    XACT_TREE=... python3 -I derive/build_designs.py

Each design's blocks, their options and the nets between them are drawn
at random, in the shapes real designs have: clocks from the clock
buffers, 3-state buses with pull-ups, I/O blocks both ways.  How they
are routed is APR's doing, so a decode that finds the same design again
owes nothing to this project's own derivation.  Writes
tests/designs/NAME.lca, the design as routed, and NAME.bit.
"""

import pathlib
import random
import re
import shutil
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import xact  # noqa: E402
from solve_blocks import depends_on_all, equation  # noqa: E402

DESIGNS = xact.ROOT / "tests" / "designs"
LETTERS = "ABCDEFGHIJKL"
# name -> (part, package, seed, logic blocks, I/O blocks, buses).
RANDOM = {
    "small": ("XC3042", "PC84", 1, 12, 14, 0),
    "logic": ("XC3042", "PC84", 2, 60, 40, 0),
    "buses": ("XC3042", "PC84", 3, 36, 40, 6),
    "dense": ("XC3042", "PC84", 4, 110, 60, 4),
    "quad": ("XC3042", "PQ100", 5, 60, 70, 4),
    "smalla": ("XC3042A", "PC84", 6, 12, 14, 2),
    "logica": ("XC3042A", "PC84", 7, 60, 40, 4),
    "densea": ("XC3042A", "PC84", 8, 110, 60, 6),
    "quada": ("XC3042A", "PQ100", 9, 80, 70, 6),
}
PACKAGE_PINS = {"PC84": 84, "PQ100": 100}
# Pins that are not I/O blocks (data sheet, 7-67 and 7-69), and those of
# the dedicated clock inputs and the crystal.
FIXED_PINS = {
    "PC84": {1, 12, 22, 31, 32, 43, 54, 55, 64, 74, 13, 57, 53},
    "PQ100": {16, 27, 28, 29, 41, 52, 54, 55, 53, 66, 77, 78, 79, 80, 91, 2, 3, 4, 30, 82, 76},
}
# How far apart a net's pins may be, and how many it may have.
REACH = 4
MOST_LOADS = 5


class Design:
    def __init__(self, package, seed, logic, io, buses):
        self.random = random.Random(seed)
        self.package = package
        tiles = [row + column for row in LETTERS for column in LETTERS]
        self.tiles = sorted(self.random.sample(tiles, logic))
        pins = [pin for pin in range(1, PACKAGE_PINS[package] + 1) if pin not in FIXED_PINS[package]]
        self.io = [f"P{pin}" for pin in sorted(self.random.sample(pins, min(io, len(pins))))]
        self.buses = buses
        self.nets, self.records = {}, []
        # Every output that may drive a load, by where it is.
        self.sources = []

    def near(self, tile, where):
        return tile is None or where is None or (
            abs(LETTERS.index(tile[0]) - LETTERS.index(where[0])) <= REACH
            and abs(LETTERS.index(tile[1]) - LETTERS.index(where[1])) <= REACH)

    def load(self, pin, tile, limit=MOST_LOADS):
        """Puts a load on a net whose source is near."""
        open_ = [source for source, where in self.sources
                 if self.near(tile, where) and len(self.nets.setdefault(source, [])) < limit]
        if not open_:
            open_ = [source for source, _ in self.sources]
        self.nets.setdefault(self.random.choice(open_), []).append(pin)

    def table(self):
        while not depends_on_all(table := [self.random.randrange(2) for _ in range(16)]):
            pass
        return table

    def logic_block(self, tile):
        """The block's records; its loads wait in self.waiting."""
        pick = self.random.choice
        base = pick(("FG", "FG", "FG", "F", "FGM"))
        registered = pick((False, True))
        dx, dy = pick(("DI", "F")), pick(("DI", "G"))
        result = {"FG": ("F", "G"), "F": ("F", "F"), "FGM": ("M", "M")}[base]
        x = pick(("QX", result[0])) if registered else result[0]
        y = pick(("QY", result[1])) if registered else result[1]
        used = set()
        if base == "F":
            table = self.table() + self.table()
            equations, config = [equation("F", ("A", "B", "C", "D", "E"), table)], "F:A:B:C:D:E"
            used |= set("ABCDE")
        else:
            f_inputs = ("A", "QX" if x == "QX" else "B", "C", "D")
            g_inputs = ("A", "B", "QY" if y == "QY" else "C", pick("DE") if base == "FG" else "D")
            equations = [equation("F", f_inputs, self.table()), equation("G", g_inputs, self.table())]
            config = f"F:{':'.join(f_inputs)} G:{':'.join(g_inputs)}"
            used |= set(f_inputs) | set(g_inputs) | ({"E"} if base == "FGM" else set())
        used -= {"QX", "QY"}
        flip_flops = "QX" in (x, *config.replace(" ", ":").split(":")) or y == "QY"
        clock = enable = reset = ""
        data = ["", ""]
        if flip_flops:
            clock = pick(("K", "K:NOT"))
            used.add("K")
            if pick((0, 1)):
                enable = "EC"
                used.add("EC")
            if pick((0, 0, 1)):
                reset = "RD"
                used.add("RD")
            data = [dx if dx == "DI" else result[0], dy if dy == "DI" else result[1]]
            if x != "QX":
                data[0] = ""
            if y != "QY":
                data[1] = ""
            if "DI" in data:
                used.add("DI")
        self.records += [f"Editblk {tile}", f"Base {base}",
                         f"Config X:{x} Y:{y} {config} DX:{data[0]} DY:{data[1]} CLK:{clock} "
                         f"RSTDIR:{reset} ENCLK:{enable}", *equations, "Endblk"]
        self.sources += [(f"{tile}.X", tile), (f"{tile}.Y", tile)]
        return [(f"{tile}.{pin}", tile) for pin in sorted(used)]

    def io_block(self, pin):
        pick = self.random.choice
        kind = pick(("in", "in", "out", "both"))
        into, out, tri, loads = [], [], [], []
        if kind != "out":
            into.append("I")
            self.sources.append((f"{pin}.I", None))
        if kind != "in":
            out.append("O")
            loads.append((f"{pin}.O", None))
            out += [option for option in ("NOT", "FAST") if pick((0, 1))]
        if kind == "both":
            tri = ["T", *(["NOT"] if pick((0, 1)) else [])]
            loads.append((f"{pin}.T", None))
        self.records += [f"Editblk {pin}", "Base IO",
                         f"Config IN:{':'.join(into)} OUT:{':'.join(out)} TRI:{':'.join(tri)}", "Endblk"]
        return loads

    def bus(self, number):
        """A horizontal Longline with a few 3-state buffers and pull-ups."""
        row, line = LETTERS[1 + number], 1 + number % 2
        columns = sorted(self.random.sample(LETTERS, 3))
        buffers = [f"TBUF.{row}{column}.{line}" for column in columns]
        ends = [f"PU.{row}{end}.{line}.O" for end in "AM"][:self.random.choice((1, 2))]
        name = f"{buffers[0]}.O"
        self.nets[name] = [f"{buffer}.O" for buffer in buffers[1:]] + ends
        readers = [tile for tile in self.tiles if tile[0] in (row, LETTERS[number])]
        self.bus_readers.append((name, readers, "D" if line == 1 else "A"))
        return [(f"{buffer}.{pin}", row + column) for buffer, column in zip(buffers, columns) for pin in "IT"]

    def build(self):
        self.bus_readers, waiting = [], []
        for pin in self.io:
            waiting += self.io_block(pin)
        for tile in self.tiles:
            waiting += self.logic_block(tile)
        for number in range(self.buses):
            waiting += self.bus(number)
        self.nets["TCLKIN.I"] = ["GCLK.I"]
        self.nets["GCLK.O"] = []
        self.nets["ACLK.O"] = []
        taken = set()
        for name, readers, pin in self.bus_readers:
            for tile in readers[:2]:
                if (f"{tile}.{pin}", tile) in waiting and f"{tile}.{pin}" not in taken:
                    taken.add(f"{tile}.{pin}")
                    self.nets[name].append(f"{tile}.{pin}")
        self.random.shuffle(waiting)
        for pin, tile in waiting:
            if pin in taken:
                continue
            if pin.endswith(".K"):
                self.nets[self.random.choice(("GCLK.O", "GCLK.O", "ACLK.O"))].append(pin)
            else:
                self.load(pin, tile)
        if self.nets["ACLK.O"]:
            self.load("ACLK.I", None)
        else:
            del self.nets["ACLK.O"]
        body = []
        for number, (source, loads) in enumerate(self.nets.items()):
            if loads:
                body += xact.records("Addnet", f"N{number}", [source, *loads])
        return body + self.records


def main():
    DESIGNS.mkdir(parents=True, exist_ok=True)
    work = xact.WORK / "designs"
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    names = sys.argv[1:] or list(RANDOM)
    commands = []
    for name in names:
        part, package, seed, *sizes = RANDOM[name]
        body = Design(package, seed, *sizes).build()
        text = xact.lca(part, body, package=part.removeprefix("XC") + package, max_line=xact.LINE_LIMIT)
        dos = name.upper()
        (work / f"{dos}.LCA").write_text(text)
        commands += [f"apr -l -p -w -o {dos}A.OUT {dos}.LCA {dos}R.LCA", f"makebits {dos}R.LCA > {dos}.MB"]
    xact.session(work, commands)
    for name in names:
        dos = name.upper()
        report = work / f"{dos}A.OUT"
        output = report.read_text(encoding="latin-1") if report.is_file() else "no report"
        unrouted = re.search(r"There are (\d+) unrouted load pins", output)
        built = work / f"{dos}R.BIT"
        if not built.is_file() or not unrouted or unrouted[1] != "0":
            print(f"{name}: not built: {unrouted[0] if unrouted else output[-400:]}")
            continue
        # Without the date in APR's comments, a rebuild changes nothing.
        routed = (work / f"{dos}R.LCA").read_text(encoding="latin-1")
        lines = [line.rstrip() for line in routed.splitlines() if not line.startswith((";", "Netdelay"))]
        (DESIGNS / f"{name}.lca").write_text("\n".join(lines) + "\n")
        shutil.copyfile(built, DESIGNS / f"{name}.bit")
        print(f"{name}: built")


if __name__ == "__main__":
    main()
