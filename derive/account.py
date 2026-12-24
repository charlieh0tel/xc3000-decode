#!/usr/bin/env python3
"""Find what the bits no feature owns are.

    XACT_TREE=... python3 -I derive/account.py PART

MakeBits's -l writes the place of every readback bit, where the part puts
the state of a flip-flop or pad when it is read back, and -m a mask with
a zero for each bit that configures nothing: a frame's start bit, the
readback bits, and the unused.

Writes PART.account.json: "blank", the bits that are zero in the blank
bitstream other than start bits; "state", {bit: [block's bit, latch]};
and "unused".
"""

import json
import pathlib
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import xact  # noqa: E402

# "Bit offset frame frame-offset Block=B Latch=L": frames count from 1,
# and their offsets down from the first stop bit.
STATE = re.compile(r"^Bit\s+\d+\s+(\d+)\s+(\d+)\s+Block=(\S+)\s+Latch=(\S+)", re.MULTILINE)
STOP_BITS = 3
FIRST_STOP_BIT = xact.FRAME_BITS - STOP_BITS


def main():
    part = sys.argv[1]
    name = f"account-{part}"
    design = xact.lca(part, [])
    blank = xact.data_bits(xact.makebits(f"{name}-blank", [design])[0][0])
    # -m writes the mask in the bitstream's place.
    xact.makebits(f"{name}-mask", [design], "-m -l")
    directory = xact.WORK / f"{name}-mask" / "000"
    mask = xact.data_bits((directory / "D0.MSK").read_bytes())
    start = {bit for bit in range(xact.FRAMES * xact.FRAME_BITS) if bit % xact.FRAME_BITS == 0}
    stop = {bit for bit in range(xact.FRAMES * xact.FRAME_BITS) if bit % xact.FRAME_BITS >= FIRST_STOP_BIT}
    state = {}
    for frame, offset, block, latch in STATE.findall((directory / "D0.LL").read_text()):
        state[(int(frame) - 1) * xact.FRAME_BITS + FIRST_STOP_BIT - int(offset)] = [block, latch]
    zero = {bit for bit, value in enumerate(mask) if value == "0"}
    if (set(state) | start) - zero or stop & zero:
        raise SystemExit("a readback or start bit not masked, or a stop bit masked")
    result = {"blank": [bit for bit, value in enumerate(blank) if value == "0" and bit % xact.FRAME_BITS],
              "state": state, "unused": sorted(zero - start - set(state))}
    print(f"{part}: {len(start) + len(stop)} framing, {len(state)} readback, {len(result['unused'])} unused, "
          f"{len(mask) - len(zero) - len(stop)} configure")
    (xact.WORK / f"{part}.account.json").write_text(json.dumps(result, indent=0))


if __name__ == "__main__":
    main()
