#!/usr/bin/env python3
"""Build the XC3042 designs of XACT's own application notes, to decode.

    XACT_TREE=... XAPP_TREE=... python3 -I derive/build_xapp.py
    ROUTED_DESIGNS=target/derive/xapp cargo test -- --ignored

XAPP_TREE is the CD's XAPP directory.  The designs are Xilinx's, so they
and their bitstreams stay in target/, which git ignores.
"""

import os
import pathlib
import re
import shutil
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import xact  # noqa: E402

DESIGN = re.compile(r"^Design\s+(3042A?(?:PC84|PQ100))\b", re.MULTILINE | re.IGNORECASE)


def main():
    source = pathlib.Path(os.environ["XAPP_TREE"])
    found = {}
    for path in sorted(source.rglob("*")):
        if path.suffix.lower() == ".lca" and path.is_file():
            text = path.read_text(encoding="latin-1")
            if DESIGN.search(text):
                found["-".join(path.relative_to(source).with_suffix("").parts).lower()] = text
    built = xact.makebits("xapp-build", [text.replace("\r", "").replace("\n", "\r\n") for text in found.values()])
    target = xact.WORK / "xapp"
    shutil.rmtree(target, ignore_errors=True)
    target.mkdir()
    for (name, text), (bitstream, output) in zip(found.items(), built):
        if bitstream is None:
            print(f"{name}: no bitstream: {output.strip().splitlines()[-1]}")
            continue
        (target / f"{name}.bit").write_bytes(bitstream)
        (target / f"{name}.lca").write_text(text)
    print(f"{len(found)} designs in {target}")


if __name__ == "__main__":
    main()
