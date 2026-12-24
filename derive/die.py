"""The die's lines as the connections' places show them.

A line's name is the same from one end of the die to the other, but the
line is not: a switch matrix cuts the local lines through it, and some
connections, "joints" here, join a line to itself across a gap.  This
module names each piece, a segment, and says which two nodes, segments
or block pins, each connection joins.  check_segments.py holds every
rule here against XDelay.
"""

import bisect
import collections
import json
import re

import xact

LETTERS = "ABCDEFGHIJKLM"
LINE = re.compile(r"^(row|col)\.([A-M])\.(local|long)\.(\d+)$")
SWITCH = re.compile(r"^([A-M]{2})\.20\.1\.(\d+)-(\d+)$")
ROUTING_LOCALS = range(1, 6)
# The names a joint has in place of its second line: the place along the
# line where the gap is.
JOINTS = {
    "row": re.compile(r"^col\.([B-L]\.local\.8|[A]\.local\.[67]|G\.local\.6)$"),
    "col": re.compile(r"^row\.([B-L]\.local\.0|M\.local\.11|G\.local\.6)$"),
}
# Where rows A and M's Longlines and local lines meet the corner muxes,
# col.A.local.6 and 7 are not gaps: see CLOCK_STUBS.
CORNER_ROWS = "AM"
# The inputs of the eight die-edge clock lines' multiplexers cross short
# lines of their own, one on each side of a corner; a stub's name says
# only where it is.  (corner, stub) -> the clock line it feeds, from
# check_corners.py.
CLOCK_STUBS = {
    ("TL", "col.A.local.11"): "row.A.local.10", ("TL", "row.A.local.6"): "row.A.local.10",
    ("TL", "col.A.local.7"): "col.A.local.12", ("TL", "row.A.local.7"): "col.A.local.12",
    ("TR", "col.M.local.8"): "col.M.local.6", ("TR", "row.A.local.9"): "col.M.local.6",
    ("TR", "col.M.local.9"): "row.A.local.11", ("TR", "row.A.local.7"): "row.A.local.11",
    ("BL", "row.M.local.10"): "col.A.local.13", ("BL", "col.A.local.10"): "col.A.local.13",
    ("BL", "col.A.local.7"): "row.M.local.7", ("BL", "row.M.local.9"): "row.M.local.7",
    ("BR", "col.M.local.10"): "row.M.local.6", ("BR", "row.M.local.8"): "row.M.local.6",
    ("BR", "col.M.local.9"): "col.M.local.7", ("BR", "row.M.local.9"): "col.M.local.7",
}
# The connection from each multiplexer to its line.
CLOCK_OUTPUTS = {
    "row.A.local.10:col.A.local.11": "row.A.local.10", "row.A.local.11:col.A.local.12": "col.A.local.12",
    "row.A.local.8:col.M.local.6": "col.M.local.6", "row.A.local.11:col.M.local.7": "row.A.local.11",
    "row.M.local.10:col.A.local.13": "col.A.local.13", "row.M.local.7:col.A.local.7": "row.M.local.7",
    "row.M.local.6:col.M.local.10": "row.M.local.6", "row.M.local.7:col.M.local.7": "col.M.local.7",
}


def is_line(end):
    return bool(LINE.match(end))


class Die:
    def __init__(self, places, switches):
        self.places = {pip: tuple(place) for pip, place in places.items()}
        self.position = {}
        for pip, (x, y) in self.places.items():
            for end in pip.split(":"):
                if is_line(end):
                    self.position[end] = y if end.startswith("row") else x
        self.middle_x = self.position["col.G.local.1"]
        self.middle_y = self.position["row.G.local.1"]
        self.cuts = collections.defaultdict(set)
        # Every row crosses every column at a switch matrix but at the die's
        # corners.
        for (row, column), pairs in switches.items():
            for number in ROUTING_LOCALS if pairs else ():
                self.cuts[f"row.{row}.local.{number}"].add(self.position[f"col.{column}.local.3"])
                self.cuts[f"col.{column}.local.{number}"].add(self.position[f"row.{row}.local.3"])
        for pip in self.places:
            if joint := self.joint(pip):
                self.cuts[joint[0]].add(joint[1])
        self.sorted_cuts = {line: sorted(cuts) for line, cuts in self.cuts.items()}

    def corner(self, place):
        x, y = place
        return ("T" if y > self.middle_y else "B") + ("L" if x < self.middle_x else "R")

    def stub(self, pip):
        """(source line, clock line) of a clock multiplexer's input."""
        if pip in CLOCK_OUTPUTS:
            return None
        first, second = pip.split(":")
        for line, stub in ((first, second), (second, first)):
            clock = CLOCK_STUBS.get((self.corner(self.places[pip]), stub))
            other = LINE.match(line)
            if clock and other and (line.endswith(tuple(f"local.{n}" for n in ROUTING_LOCALS)) or other[3] == "long"):
                if other[2] in "AM":
                    return line, clock
        return None

    def joint(self, pip):
        """(line, where) if the connection joins a line across a gap."""
        if pip in CLOCK_OUTPUTS or not all(map(is_line, pip.split(":"))) or self.stub(pip):
            return None
        first, second = pip.split(":")
        for line, other in ((first, second), (second, first)):
            if JOINTS[line[:3]].match(other):
                return line, self.position[other]
        return None

    def segment(self, line, at):
        """The segment of LINE at a place along it: "LINE" or "LINE/2"."""
        cuts = self.sorted_cuts.get(line, [])
        return f"{line}/{bisect.bisect(cuts, at)}" if cuts else line

    def nodes(self, pip):
        """The two nodes a connection joins."""
        if match := SWITCH.match(pip):
            return tuple(self.box_node(match[1], int(pin)) for pin in (match[2], match[3]))
        x, y = self.places[pip]
        if pip in CLOCK_OUTPUTS:
            return f"mux.{CLOCK_OUTPUTS[pip]}", CLOCK_OUTPUTS[pip]
        if stub := self.stub(pip):
            line, clock = stub
            return self.segment(line, x if line.startswith("row") else y), f"mux.{clock}"
        if joint := self.joint(pip):
            line, at = joint
            return self.segment(line, at - 0.5), self.segment(line, at + 0.5)
        return tuple(self.segment(end, x if end.startswith("row") else y) if is_line(end) else end
                     for end in pip.split(":"))

    def box_node(self, tile, pin):
        """The segment a switch matrix's pin is on: 0 to 4 along its top
        from the left, 5 to 9 down its right side, 10 to 14 along its
        bottom from the right, 15 to 19 up its left."""
        row, column = tile
        side, index = divmod(pin, 5)
        x, y = self.position[f"col.{column}.local.3"], self.position[f"row.{row}.local.3"]
        number = index + 1 if side < 2 else 5 - index
        if side in (0, 2):
            return self.segment(f"col.{column}.local.{number}", y + 3 if side == 0 else y - 3)
        return self.segment(f"row.{row}.local.{number}", x + 3 if side == 1 else x - 3)


def load(part):
    located = json.loads((xact.WORK / f"{part}.places.json").read_text())
    listing = json.loads((xact.WORK / f"{part}.pips.json").read_text())
    return Die(located["places"], listing["switches"]), listing
