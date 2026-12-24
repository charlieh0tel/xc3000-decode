# Design

A decoder for the configuration bitstreams of Xilinx's XC3000 family,
the XC3042 and XC3042A first.

## The rule

The decoder is independent of every other one.  Each bit's meaning comes
from XACT 6.0.1, Xilinx's own software of 1996, or from the data sheet
("XC3000 Series Field Programmable Gate Arrays", Version 3.1, November
9, 1998), and `derive/` holds the script that found it.

- What is read is what XACT's programs write: MakeBits's bitstreams,
  its messages, the design it writes back, its logic-allocation file,
  and XDelay's delays.
- XACT's own data files (`DATA/*.DIE`, `*.BSD`, `*.PKG`) are not opened.
  They are Xilinx's work, not a program's output, and a table copied
  from them would be Xilinx's too.
- No file of Xilinx's is here, nor any design but our own.
- The viewer at github.com/Arisotura/xc3000 has no license.  Nothing
  here is taken from it, or from a program that reads it.  Where another
  decoder disagrees with this one, XACT decides.

## Approach

XACT builds a bitstream from a design written as text, an LCA file, so
a bit's meaning is found by building designs that differ in what they
program and seeing which bits differ.  Three things make that fast:

- MakeBits builds a design whatever its electrical sense: any set of
  connections, on a net of any pins.  It names what it does not know, so
  a list of all connections is had by offering it every name.
- One DOSBox-X session runs many designs, about one a second.
- One design tests hundreds of connections at once.  A connection's bits
  are those that differ in every design with it; the answer is accepted
  only when the bits of what a design programs are exactly the bits that
  differ, for every design.

| Script | Finds | From |
| ------ | ----- | ---- |
| `enumerate_pips.py` | every connection's name | MakeBits's refusals of 1.8 million candidate names |
| `locate_pips.py` | each connection's place on the die, and which names are another's alias | the design MakeBits writes back (`-w`) |
| `solve_pips.py` | the bits of each connection to a block's pin, and in the switch matrices | random designs |
| `solve_lines.py` | the bits of each connection between two lines, either way | nets of one source |
| `solve_blocks.py` | the bits of the logic blocks, I/O blocks and options | random block configurations |
| `check_segments.py` | that the lines' segments are what `die.py` says | XDelay: routed or not |
| `make_tables.py` | the tables | all of the above |

`target/derive/` has every design and what XACT made of it.

## The lines

A line's name, `row.F.local.3`, is one from edge to edge of the die, but
the line is not: a switch matrix cuts the general-purpose lines at every
crossing, and *joints*, connections such as `row.B.local.1:col.C.local.8`,
join a line to itself across a gap.  `die.py` cuts each line at those
places, by the coordinates XACT gives, and names the pieces.  That rule
is the one thing not read directly from XACT, so `check_segments.py`
holds it to XDelay: a load anywhere on a segment is routed from a source
on it, and a load on the next segment is not.

## The crate

One package: a library that does no I/O, and a command, `xc3000-decode`,
that reads a `.bit` and writes JSON.

- `bitstream`: finds the header in either bit order, checks the length
  count, every frame's start and stop bits, and the postamble.
- `part`: the parts, their frame format and packages' pins.
- `table`: reads the derived tables, compiled in as text.
- `decode`: bits to blocks, connections and options; the account of
  every bit.
- `net`: connections to nets.
- `report`: the JSON.

## The tables

`tables/*.txt`: a line a fact, sorted, with a comment header naming the
script that wrote it, so that a change in the derivation is a diff that
can be read.  A bit is `frame.position`, both from 0, position 0 being
the frame's start bit.  A bit is *on* when it differs from the blank
bitstream.

## Completeness

Three measures, and `cargo test` checks the first two:

- every connection MakeBits accepts is in the tables, or is an alias;
- every bit of the frames is one of: named by a table, constant (the
  start and stop bits), a readback position (MakeBits's `-l` file), or
  never used (no design here changes it).  Anything set outside the
  first group is reported as unexplained, never dropped;
- every test design decodes to what XACT's routed LCA says.

## JSON

The report has the keys `netlist.py` and `netstats.py` of the smartclock
project read, so that it can take the place of what they read today, and
adds `unexplained`, the bits set that no table explains, and `account`,
the count of bits by kind.

## Risks

- A connection whose bits are all as in the blank bitstream cannot be
  seen: it is the default input of its multiplexer, and is on whenever
  the multiplexer is used and nothing else is selected.
- MakeBits is held to be right.  Nothing here was tried on a chip.
- The segments are inferred, and checked, as above.
