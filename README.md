# xc3000-decode

Decodes the configuration bitstreams of Xilinx's XC3000 family of FPGAs
to a design: logic blocks and their functions, I/O blocks, clock
buffers, 3-state buffers, pull-ups, options, and the nets that join
them.  It knows the XC3042 and the XC3042A, in the PC84, PQ100 and
PG132 packages.

    cargo run --release -- design.bit > design.json
    cargo run --release -- --part xc3042a --package pq100 design.bit

The input is MakeBits's `.bit`, or the raw bytes in either bit order,
with anything before the header.  The header, length count, every
frame's start and stop bits and the postamble are checked.  A bit that
is on that the tables do not explain is always reported: in the JSON's
`unexplained` and `messages`, on standard error, and by the exit status,
2 (1 is a file that is not a sound bitstream).

The JSON names the commit the decoder was built from, and so does
`xc3000-decode --version`.  To install one commit's:

    cargo install --locked --git https://github.com/charlieh0tel/xc3000-decode --rev COMMIT

Every bit's meaning was derived from the output of XACT 6.0.1, Xilinx's
own software, with nothing taken from any other decoder: `DESIGN.md`.

## Deriving the tables

`tables/` is generated.  To make it again needs DOSBox-X, Python 3 and
an XACT 6.0.1 tree, the `XACT` directory of the CD "XACT_STEP_960628",
which is Xilinx's and is not here.  `derive/fetch.sh` downloads the CD
from archive.org into `target/xact/` and prints where its trees are:

    export XACT_TREE=/path/to/XACT
    derive/all.sh XC3042
    derive/all.sh XC3042A

XACT runs only inside DOSBox-X, on a read-only mount, four sessions at
once (`XACT_JOBS`).  A part takes about an hour.  The work is left in
`target/derive/`, and a step whose designs have not changed uses what is
there.

## Testing

`cargo test` needs no XACT.  `tests/designs/` has designs written for
this, as XACT routed them, and the bitstreams it made of them;
`derive/build_designs.py` builds those that are drawn at random, and
`derive/build_written.py` those written by hand, whose sources are in
`derive/designs/`.  A bitstream built again differs in its header's date
alone.
Xilinx's own designs, from the CD's `XAPP` directory, can be checked too,
and stay in `target/`:

    XAPP_TREE=/path/to/XAPP derive/build_xapp.py
    ROUTED_DESIGNS=target/derive/xapp cargo test --test routed -- --ignored

A bitstream whose design is lost is checked by having XACT build the
decode again, which must give the same bits:

    python3 -I derive/rebuild.py design.json design.bit

## Earlier work

Ken Shirriff reverse-engineered the XC2064, the first FPGA, and wrote a
viewer for its bitstreams (<https://github.com/shirriff/xc2064>);
Arisotura's XC3000 viewer (<https://github.com/Arisotura/xc3000>) builds
on it, and decoded this family years before this did.  Nothing here is
taken from either, but they showed that it could be done.

## License

GPL-3.0-only.  Xilinx and XACT are trademarks of their owner, which has
nothing to do with this project.
