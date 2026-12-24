//! Decodes the configuration bitstreams of Xilinx's XC3000 family of
//! FPGAs: the XC3042 and XC3042A.
//!
//! [`Design::decode`](design::Design::decode) finds the bitstream in a file's bytes, checks its
//! header, length count, every frame and the postamble, and gives the
//! design: the logic blocks, I/O blocks, clock buffers, 3-state buffers
//! and pull-ups, the options, and the nets that join them.  It does no
//! I/O.
//!
//! Every bit's meaning was derived from the output of XACT 6.0.1,
//! Xilinx's own software: `DESIGN.md` says how, and `derive/` has the
//! scripts.  A bit that is on that no table explains is always reported,
//! in [`Design::unexplained`](design::Design::unexplained).

pub mod bitstream;
pub mod decode;
pub mod design;
mod equation;
pub mod io_block;
pub mod logic_block;
pub mod part;
pub mod table;

use thiserror::Error;

use crate::bitstream::BitstreamError;
use crate::table::TableError;

/// Why a decode failed.
#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Bitstream(#[from] BitstreamError),
    /// A fault of this crate's, not of the bitstream's.
    #[error(transparent)]
    Table(#[from] TableError),
}
