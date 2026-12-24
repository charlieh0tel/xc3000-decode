//! Finding a bitstream's header and checking everything around its data.
//!
//! The format is the data sheet's (Version 3.1, "Program Data", 7-19 on,
//! and Figure 22): a header of dummy ones, a preamble, a 24-bit length
//! count and four ones; the frames, each a zero, its data and three
//! ones; and a postamble of four ones.  The count takes in one bit more
//! for each device, which `MakeBits` writes as a one.  `MakeBits` 5.2 gives
//! the count of just those; the data sheet's (7-20) is of them made up
//! to whole bytes, less two to four.

use std::ops::RangeInclusive;

use thiserror::Error;

use crate::part::Format;

/// The dummy bits the length count takes in, and the fewest a part
/// needs: a header may be written with less than all eight.
const DUMMY_BITS: usize = 8;
const LEAST_DUMMY_BITS: usize = 4;
const PREAMBLE: [bool; 4] = [false, false, true, false];
const COUNT_BITS: usize = 24;
const HEADER_STOP: [bool; 4] = [true; 4];
/// The bits from the preamble to the first frame.
const LEAD_BITS: usize = PREAMBLE.len() + COUNT_BITS + HEADER_STOP.len();
const POSTAMBLE_BITS: usize = 4;
/// The bits each device in a chain adds to the length count.
const DEVICE_BITS: usize = 1;
const STOP_BITS: usize = 3;
/// How many clocks before the end of a bitstream made up to whole bytes
/// its length count may be reached, by the timing of DONE and RESET (7-20).
const STARTUP_CLOCKS: RangeInclusive<usize> = 2..=4;

/// Why the input is not a bitstream this crate reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum BitstreamError {
    #[error(
        "no configuration header: neither bit order has a preamble with a length count this crate knows"
    )]
    NoHeader,
    #[error("length count {found} at bit {offset}, not a known part's: {known}")]
    LengthCount {
        found: usize,
        offset: usize,
        /// The bits of the only format known.
        known: usize,
    },
    #[error("cut short: {needed} bits from the preamble on, {found} there")]
    CutShort { needed: usize, found: usize },
    #[error("frame {frame}: its start bit is not zero")]
    StartBit { frame: usize },
    #[error("frame {frame}: its three stop bits are not ones")]
    StopBits { frame: usize },
    #[error("the postamble is not four ones")]
    Postamble,
}

/// Which bit of each byte of the input comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitOrder {
    MostSignificantFirst,
    LeastSignificantFirst,
}

/// A configuration whose header, length count, frames and postamble are
/// all as they should be.
#[derive(Debug, Clone)]
pub struct Bitstream {
    order: BitOrder,
    preamble: usize,
    length_count: usize,
    format: Format,
    /// The frames' bits, end to end.
    data: Vec<bool>,
}

impl Bitstream {
    /// Finds and checks the configuration in `bytes`, whatever comes
    /// before its header.
    ///
    /// # Errors
    ///
    /// The first thing wrong with the likeliest header, the one that
    /// gets furthest.
    pub fn parse(bytes: &[u8], format: Format) -> Result<Self, BitstreamError> {
        let known = length_count(format);
        let mut wrong_count = None;
        let mut failure = None;
        for order in [
            BitOrder::MostSignificantFirst,
            BitOrder::LeastSignificantFirst,
        ] {
            let bits = unpack(bytes, order);
            for (preamble, found) in headers(&bits) {
                if !is_length_count(found, known) {
                    wrong_count.get_or_insert(BitstreamError::LengthCount {
                        found,
                        offset: preamble,
                        known,
                    });
                    continue;
                }
                match check(&bits[preamble..], format) {
                    Ok(data) => {
                        return Ok(Self {
                            order,
                            preamble,
                            length_count: found,
                            format,
                            data: data.to_vec(),
                        });
                    }
                    Err(error) => {
                        failure.get_or_insert(error);
                    }
                }
            }
        }
        Err(failure.or(wrong_count).unwrap_or(BitstreamError::NoHeader))
    }

    #[must_use]
    pub fn order(&self) -> BitOrder {
        self.order
    }

    /// Where the preamble starts, in bits from the start of the input.
    #[must_use]
    pub fn preamble(&self) -> usize {
        self.preamble
    }

    #[must_use]
    pub fn length_count(&self) -> usize {
        self.length_count
    }

    #[must_use]
    pub fn format(&self) -> Format {
        self.format
    }

    /// A sound bitstream of these data bits.
    #[cfg(test)]
    pub(crate) fn of_data(data: Vec<bool>, format: Format) -> Self {
        Self {
            order: BitOrder::MostSignificantFirst,
            preamble: DUMMY_BITS,
            length_count: length_count(format),
            format,
            data,
        }
    }

    /// Whether a bit is a one, by its place in the frames end to end.
    pub(crate) fn bit(&self, bit: usize) -> bool {
        self.data[bit]
    }
}

fn is_length_count(count: usize, bits: usize) -> bool {
    let whole = bits.next_multiple_of(8);
    count == bits || STARTUP_CLOCKS.contains(&(whole.saturating_sub(count)))
}

/// The bits a length count takes in.
fn length_count(format: Format) -> usize {
    DUMMY_BITS + LEAD_BITS + format.data_bits() + POSTAMBLE_BITS + DEVICE_BITS
}

fn unpack(bytes: &[u8], order: BitOrder) -> Vec<bool> {
    let place = |index: u8| match order {
        BitOrder::MostSignificantFirst => 7 - index,
        BitOrder::LeastSignificantFirst => index,
    };
    bytes
        .iter()
        .flat_map(|byte| (0..8).map(move |index| byte >> place(index) & 1 == 1))
        .collect()
}

/// Every place a preamble could be, and the length count after it.
fn headers(bits: &[bool]) -> impl Iterator<Item = (usize, usize)> + '_ {
    bits.windows(LEAST_DUMMY_BITS + LEAD_BITS)
        .enumerate()
        .filter_map(|(start, window)| {
            let (dummies, lead) = window.split_at(LEAST_DUMMY_BITS);
            let (preamble, rest) = lead.split_at(PREAMBLE.len());
            let (count, stop) = rest.split_at(COUNT_BITS);
            let count = count
                .iter()
                .fold(0, |value, &bit| value << 1 | usize::from(bit));
            let is_header =
                dummies.iter().all(|&bit| bit) && preamble == PREAMBLE && stop == HEADER_STOP;
            (is_header && count > DUMMY_BITS + LEAD_BITS)
                .then_some((start + LEAST_DUMMY_BITS, count))
        })
}

/// Checks the frames and postamble after a preamble, and returns the data.
fn check(bits: &[bool], format: Format) -> Result<&[bool], BitstreamError> {
    let end = LEAD_BITS + format.data_bits();
    let needed = end + POSTAMBLE_BITS;
    if bits.len() < needed {
        return Err(BitstreamError::CutShort {
            needed,
            found: bits.len(),
        });
    }
    let data = &bits[LEAD_BITS..end];
    for (index, frame) in data.chunks(format.frame_bits).enumerate() {
        if frame[0] {
            return Err(BitstreamError::StartBit { frame: index });
        }
        if !frame[format.frame_bits - STOP_BITS..]
            .iter()
            .all(|&bit| bit)
        {
            return Err(BitstreamError::StopBits { frame: index });
        }
    }
    if bits[end..needed].iter().all(|&bit| bit) {
        Ok(data)
    } else {
        Err(BitstreamError::Postamble)
    }
}

/// Whether a place in a frame is one of the bits that are the same in
/// every bitstream.
pub(crate) fn is_framing(position: usize, format: Format) -> bool {
    position == 0 || position >= format.frame_bits - STOP_BITS
}
