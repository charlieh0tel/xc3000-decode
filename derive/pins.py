#!/usr/bin/env python3
"""Find the package pin of each pad.

    XACT_TREE=... python3 -I derive/pins.py PART

XACT names an I/O block by its pad, PAD1, or by its package pin, P11.
Configured as an input, a block clears its pull-up's bit, and one of the
crystal's pads a second.  A name's number in binary says which of a few
designs configure it, so the designs that clear a bit spell the pad, and
those of a package the pin.
The data sheet's pinouts (Version 3.1, 7-67, 7-69 and 7-70) are in
tests/data_sheet.rs, which holds this to them.

Writes PART.pins.json: {package: {pad: pin or null}}.
"""

import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import xact  # noqa: E402

PADS = 96
# A pin grid's rows (JEDEC has no I and no O) and its columns.
GRID_ROWS, GRID_COLUMNS = "ABCDEFGHJKLMNP", 14
# Each package's pins, as XACT names them.
PACKAGES = {
    "PC84": [f"P{number}" for number in range(1, 85)],
    "PQ100": [f"P{number}" for number in range(1, 101)],
    "PG132": [f"{row}{column}" for row in GRID_ROWS for column in range(1, GRID_COLUMNS + 1)],
}


def numbered(part, name, blocks, package):
    """{bit cleared: number} for BLOCKS, the first of them 1."""
    texts = [xact.lca(part, [record for number, block in enumerate(blocks, 1) if number >> place & 1
                             for record in (f"Editblk {block}", "Base IO", "Config IN:I OUT: TRI:", "Endblk")],
                      package=part.removeprefix("XC") + package) for place in range(len(blocks).bit_length())]
    built = xact.makebits(f"pins-{part}-{name}", [xact.lca(part, []), *texts])
    blank = xact.data_bits(built[0][0])
    numbers = {}
    for place, (bitstream, _) in enumerate(built[1:]):
        for bit in xact.differences(blank, xact.data_bits(bitstream)):
            numbers[bit] = numbers.get(bit, 0) | 1 << place
    return numbers


def main():
    part = sys.argv[1]
    pads = numbered(part, "pads", [f"PAD{number}" for number in range(1, PADS + 1)], "PC84")
    if sorted(set(pads.values())) != list(range(1, PADS + 1)):
        raise SystemExit(f"{len(set(pads.values()))} pads found")
    result = {}
    for package, names in PACKAGES.items():
        pins = numbered(part, package, names, package)
        if set(pins) - set(pads):
            raise SystemExit(f"{package}: a pin with no pad")
        result[package] = {f"PAD{pad}": names[pins[bit] - 1] if bit in pins else None
                           for bit, pad in sorted(pads.items(), key=lambda item: item[1])}
        print(f"{part} {package}: {len(set(pins.values()))} pads bonded")
    (xact.WORK / f"{part}.pins.json").write_text(json.dumps(result, indent=0))


if __name__ == "__main__":
    main()
