"""Run XACT's MakeBits and APR headless, and read the bitstreams they write.

XACT_TREE names the XACT 6.0.1 tree (README.md, "Deriving the tables").
It is mounted read only, and nothing from it runs outside DOSBox-X.
Work goes to target/derive/, which git ignores.
"""

import concurrent.futures
import hashlib
import os
import pathlib
import re
import shutil
import subprocess

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent
WORK = ROOT / "target" / "derive"
TABLES = ROOT / "tables"
JOBS = int(os.environ.get("XACT_JOBS", "4"))
SESSION_TIMEOUT = 3600
# MakeBits cuts a longer line and loses the rest of it.
LINE_LIMIT = 1023
# An NProgram record of many names goes wrong sooner.
MAX_LINE = 400

PARTS = ("XC3042", "XC3042A")
# The part name in an LCA's Design record.
LCA_PART = {"XC3042": "3042PC84", "XC3042A": "3042APC84"}
SPEED = {"XC3042": "-70", "XC3042A": "-7"}

# The XC3042's configuration format (data sheet, "Program Data"): a
# 40-bit header, 285 frames of 108 bits, a 4-bit postamble.
HEADER_BITS = 40
FRAMES = 285
FRAME_BITS = 108
STOP_BITS = 3
PREAMBLE = b"\xff\x20"


def tree():
    path = pathlib.Path(os.environ.get("XACT_TREE", ""))
    if not (path / "MAKEBITS.EXE").is_file():
        raise SystemExit("set XACT_TREE to the XACT 6.0.1 tree (the directory of MAKEBITS.EXE)")
    return path


def session(work, commands):
    """Run DOS commands in order in one DOSBox-X session, WORK on D:."""
    config = work / "session.conf"
    lines = ["[autoexec]", f'mount c "{tree()}" -ro', f'mount d "{work}"',
             "set XACT=C:\\", "set PATH=C:\\;Z:\\", "d:", *commands, "exit"]
    config.write_text((HERE / "dosbox-x.conf").read_text() + "\n".join(lines) + "\n")
    environment = dict(os.environ, SDL_VIDEODRIVER="dummy", SDL_AUDIODRIVER="dummy")
    with open(work / "dosbox.log", "w") as log:
        subprocess.run(["dosbox-x", "-conf", str(config), "-nogui", "-nomenu", "-silent", "-exit",
                        "-fastlaunch"], env=environment, stdout=log, stderr=log, check=True,
                       timeout=SESSION_TIMEOUT)


def lca(part, body, package=None, max_line=MAX_LINE):
    """An LCA's text: the records in BODY after the part's own."""
    design = package or LCA_PART[part]
    lines = ["Version 2", f"Design {design}", f"Speed {SPEED[part]}", *body]
    too_long = [line for line in lines if len(line) > max_line]
    if too_long:
        raise ValueError(f"line too long: {too_long[0][:80]}")
    return "\r\n".join(lines) + "\r\n"


def records(keyword, net, words):
    """KEYWORD NET WORD ... records, split to MakeBits's line length."""
    lines, line = [], f"{keyword} {net}"
    for word in words:
        if len(line) + 1 + len(word) > MAX_LINE:
            lines.append(line)
            line = f"{'Addpin' if keyword == 'Addnet' else keyword} {net}"
        line += " " + word
    return lines + [line]


def xdelay(name, designs, per_session=40):
    """Each design in DESIGNS as XDelay writes it back with its delays."""
    makebits(name, designs, per_session=per_session, command="xdelay -d -w")
    return [next((WORK / name).glob(f"*/D{i}.LCA")).read_text(encoding="latin-1") for i in range(len(designs))]


def makebits(name, designs, options="", per_session=40, command="makebits"):
    """Build each LCA text in DESIGNS; returns (bitstream or None, output)
    in order.  The files stay in target/derive/NAME, and are used again
    if the same designs are asked for again."""
    work = WORK / name
    request = hashlib.sha256(repr((command, options, designs, per_session)).encode()).hexdigest()
    done = work / "done"
    fresh = not (done.is_file() and done.read_text() == request)
    if fresh:
        shutil.rmtree(work, ignore_errors=True)
    chunks = [list(range(i, min(i + per_session, len(designs))))
              for i in range(0, len(designs), per_session)]

    def run(chunk_index):
        chunk = chunks[chunk_index]
        directory = work / f"{chunk_index:03d}"
        if fresh:
            directory.mkdir(parents=True)
            for i in chunk:
                (directory / f"D{i}.LCA").write_text(designs[i])
            session(directory, [f"{command} {options} D{i}.LCA > D{i}.OUT" for i in chunk])
        results = []
        for i in chunk:
            bitstream = directory / f"D{i}.BIT"
            output = (directory / f"D{i}.OUT").read_text(encoding="latin-1")
            results.append((bitstream.read_bytes() if bitstream.is_file() else None, output))
        return results

    with concurrent.futures.ThreadPoolExecutor(JOBS) as pool:
        every = [result for results in pool.map(run, range(len(chunks))) for result in results]
    done.write_text(request)
    return every


def configuration(bitstream):
    """The configuration bits from the preamble on, as a string of 0 and 1."""
    start = bitstream.index(PREAMBLE)
    return "".join(f"{byte:08b}" for byte in bitstream[start:])


def data_bits(bitstream):
    """The frames' bits in one string; bit n is frame n // 108, bit n % 108."""
    return configuration(bitstream)[HEADER_BITS:HEADER_BITS + FRAMES * FRAME_BITS]


def differences(reference, bits):
    return frozenset(i for i, (a, b) in enumerate(zip(reference, bits)) if a != b)


def show(bit):
    return f"{bit // FRAME_BITS}.{bit % FRAME_BITS}"


def refused(output):
    """The PIP names MakeBits's output says do not exist."""
    return set(re.findall(r"`([^']+)' is not programmable", output))
