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
| `account.py` | the readback bits, and those that configure nothing | MakeBits's `-l` and `-m` files |
| `pins.py` | each pad's package pin | designs that name blocks by pad and by pin |
| `make_tables.py` | the tables | all of the above |
| `rebuild.py` | that a decode is right | MakeBits, building it again |
| `build_designs.py`, `build_written.py` | nothing: they build `tests/designs` | random designs, and `derive/designs/` |

`die.py` and `grouptest.py` are what the solvers share: where each line
is cut, and which feature a bit belongs to.  `target/derive/` has every
design and what XACT made of it.  A session costs about two seconds to
start and a design about one more, so a part takes under an hour.

What the derivation leans on, all found by trying it:

- MakeBits drops a connection its net does not reach, and one to a pin
  that is not on the net, so the design it writes back (`-w`), not the
  one given, says what a bitstream programs.
- Some connections' bits depend on the way the signal goes.  A net with
  two sources has no one way, so connections between lines are solved on
  nets of one source.
- MakeBits refuses two connections to one multiplexer, and names them.
- An I/O block's T, IK and OK depend on the block's configuration, so
  they are solved with it.
- A function's table must depend on every input, or XACT drops the input
  and its multiplexer's bits with it.

## The lines

A line's name, `row.F.local.3`, is one from edge to edge of the die, but
the line is not: a switch matrix cuts the general-purpose lines at every
crossing, and *joints*, connections such as `row.B.local.1:col.C.local.8`,
join a line to itself across a gap.  `die.py` cuts each line at those
places, by the coordinates XACT gives, and names the pieces.  That rule
is the one thing not read directly from XACT, so `check_segments.py`
holds it to XDelay: a load anywhere on a segment is routed from a source
on it, and a load on the next segment is not.

The eight die-edge clock lines each have a multiplexer at a corner of the
die.  Its inputs' names are of places, not lines, so `die.py` lists which
line each feeds, as XDelay routed them.

## The crate

One package: a library that does no I/O, and a command, `xc3000-decode`,
that reads a `.bit` and writes JSON.

- `bitstream`: finds the header in either bit order, checks the length
  count, every frame's start and stop bits, and the postamble.
- `part`: the parts, their frame format and packages' pins.
- `table`: reads the derived tables, compiled in as text.
- `decode`: bits to the table's records; the account of every bit.
- `logic_block`, `io_block`, `equation`: records to blocks.
- `design`: connections to nets, and the whole, which serializes to the
  JSON.

## The tables

`tables/*.txt`: a line a fact, sorted, with a comment header naming the
script that wrote it, so that a change in the derivation is a diff that
can be read.  A bit is `frame.position`, both from 0, position 0 being
the frame's start bit.  A bit is *on* when it differs from the blank
bitstream.

## Completeness

- Every connection MakeBits accepts is in the tables or is another
  name for one that is: `locate_pips.py` stops if MakeBits writes back a
  connection it does not know.
- Every design the solvers built is explained to the bit: the bits of
  what it programs are the bits that differ.
- Every bit of the frames is one of: owned by a record; a start or stop
  bit; a readback bit; unused, by MakeBits's mask; or unknown.  Ten are
  unknown in the XC3042, along the die's right side:
  MakeBits's mask counts them as configuration, and no design changed
  one.  A test holds the count.
- Every record alone in the blank bitstream decodes to itself.
- Every design in `tests/designs` decodes to what XACT routed.
- Every pad of the PG132, which bonds them all, is where the data sheet
  has it, and the other packages' pins of the same function are the same
  pads (`tests/data_sheet.rs`).
- `rebuild.py` writes a decode as an LCA file and has MakeBits build it
  again.  The result must be the bitstream the decode came from, bit for
  bit, but for a function XACT writes another way, which must be the same
  function.  This needs no routed design to compare with, so it is the
  check for a bitstream whose design is lost: a net decoded wrong, or
  left out, is a bit that differs.

What a bitstream cannot show, and so no decoder can:

- mode FGM with the same inputs to both functions is mode F's bits;
- a pin on its multiplexer's default input looks the same connected or
  not, so it is on a net only if its block uses it;
- an input used only by its latch looks like one not registered, unless
  something takes Q.

## JSON

The report is what the smartclock project's FPGA tools read
(<https://github.com/charlieh0tel/smartclock>, `tools/fpga/`): `netlist.py`
writes it as Verilog.  A change to a key they read breaks them.  What a
reader may not expect:

- `decoder` is this repository and the commit the decoder was built from,
  `-dirty` if from a checkout with changes, or `v` and the version if from
  no checkout.
- `clbs` and `iobs` have only the blocks that are not as the blank
  bitstream has them, or are connected.  An I/O block left out is unused,
  with its pull-up on, as the blank bitstream leaves it.
- An `equations` entry is a function's shortest sum of products or near
  it, of the inputs it depends on; `lut` is the table itself.
- `nets` have `tied`, and `unloaded` too: pins connected to a net that
  their blocks do not use, as MakeBits's tie option leaves them.  They
  are not in `destinations` or a block's `pins`.
- `nets` and `unloaded` have `connections`, the routing by XACT's names,
  and `undriven` is what connections reach no output.
- `unexplained` is every bit that is on for no reason a table gives, with
  what is near it, and `account` the count of bits by kind.
- `header` says how the bitstream was found.
- `truncatedTraces` is always empty: a net is followed to its end.
- Names are XACT's: the package `PC84`, a clock line `row.A.local.10`, an
  unbonded pad `U3`; `options` are this crate's.

A length count may be MakeBits 5.2's, or the data sheet's (7-20): the
bits made up to whole bytes, less two to four.

`--part` is not needed: a bitstream is an XC3042A's when that explains
bits the XC3042 does not.

## Where a decoder goes wrong

Each of these is in the tables, or in how they are read, and each is easy
to have otherwise and still get most designs right:

- In modes F and FGM, as in FG, the fourth input of each function is D or
  E, by a bit of its own (`fmode`).
- Whether a block's flip-flop is used, and so its K, EC, RD and DI, can
  depend on a block elsewhere that takes its output: what is in use is
  settled before any net is.
- A net can loop through the switch matrices, and a large one is hundreds
  of connections deep.
- An I/O block's pull-up is its control's default, so the bits that would
  say it are the 3-state control's when the output is used; the data
  sheet has pull-ups on inputs alone (7-7).
- A die-edge clock line takes its clock buffer directly, or one of the
  lines at its corner of the die, and its one inversion serves the input
  and the output clocks of every block on it (`clocks`, `iobin`).
- A clock buffer may drive die-edge lines alone, and so no logic block.
- At the bottom-right corner, `col.M.long.1:row.M.long.1` joins the two
  edges' Longlines, with a bit for each direction (`corner`, `corner2`).
- An XC3042A's 3-state buffer takes its input from a line, or from the
  X or Y of the block beside it, by a bit the XC3042 has not
  (`cornera`).

The names in parentheses are the designs in `tests/designs` for it.

## XACT's design files

No specification of the LCA format ships with XACT; the CD's examples
show it, and the reference manual's chapter on XDE names the records.
What the designs here needed:

- `Design 3042PC84`, `Speed -70`; `Editblk BLOCK` with `Base`, `Config`
  and `Equate`; `Addnet NAME PIN ...` and `Addpin NAME PIN ...`;
  `NProgram NAME PIP ...`.  A line ends in CR LF, and one longer than 1023
  characters is cut and the rest of its pins lost.
- A connection is `LINE:BLOCK.PIN`, `LINE:LINE`, or a switch matrix's
  pair, `TILE.20.1.N TILE.20.1.M`, pins 0 to 19.  `-l` or `-s` after one
  between lines gives its direction: from the first line to the second,
  or the second to the first.
- An I/O block is named by its package pin (`P11`) or pad (`PAD7`); a
  3-state buffer is `TBUF.CD.1`, a pull-up `PU.CA.1`, a clock buffer
  `GCLK` or `ACLK`, and its dedicated pad `TCLKIN.I` or `BCLKIN.I`.
- APR swaps a block's pins, so a routed design's inputs are not those it
  was given, and writes a mode F block of four inputs as mode FG.
- `makebits -t` ties unused interconnect to a known level, and with `-n`
  writes the design as tied, with every pin that added.
- There is no set: a logic block's flip-flops have a direct reset alone.

## Risks

- A connection whose bits are all as in the blank bitstream cannot be
  seen: it is the default input of its multiplexer, and is on whenever
  the multiplexer is used and nothing else is selected.
- MakeBits is held to be right.  Nothing here was tried on a chip.
- The segments are inferred, and checked, as above.
- XACT's APR does not take an XC3042A, so the routed XC3042A designs in
  `tests/designs` use what the XC3042 has, but for one routed by hand.
  Xilinx's application-note designs (`build_xapp.py`) use the rest.
