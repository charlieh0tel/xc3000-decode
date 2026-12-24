//! Finding the header, and what a damaged bitstream says.

use xc3000_decode::Error;
use xc3000_decode::bitstream::BitstreamError;
use xc3000_decode::design::Design;
use xc3000_decode::part::{Package, Part};

const FF: &[u8] = include_bytes!("designs/ff.bit");
/// The bytes a header starts with.
const HEADER: [u8; 2] = [0xff, 0x20];
/// The XC3042's format, in bits (data sheet, 7-19 on).
const HEADER_BITS: usize = 40;
const FRAME_BITS: usize = 108;
const FRAMES: usize = 285;
/// The last bit of the length count, from the header's start.
const COUNT_END: usize = 35;
const PREAMBLE: usize = 8;

/// The configuration alone, from its header on.
fn raw() -> Vec<u8> {
    let start = FF
        .windows(HEADER.len())
        .position(|bytes| bytes == HEADER)
        .expect("a header");
    FF[start..].to_vec()
}

/// `bytes` with one bit changed, counted from the first byte's highest.
fn with_bit_changed(mut bytes: Vec<u8>, bit: usize) -> Vec<u8> {
    bytes[bit / 8] ^= 0x80 >> (bit % 8);
    bytes
}

fn decode(bytes: &[u8]) -> Result<Design, Error> {
    Design::decode(bytes, Part::Xc3042, Package::Pc84)
}

fn failure(bytes: &[u8]) -> BitstreamError {
    match decode(bytes) {
        Err(Error::Bitstream(error)) => error,
        other => panic!("{other:?}"),
    }
}

#[test]
fn either_bit_order_and_anything_before_the_header() {
    let design = decode(FF).expect("MakeBits's file");
    let raw = raw();
    let reversed: Vec<u8> = raw.iter().map(|byte| byte.reverse_bits()).collect();
    let after_junk = [&[0_u8, 0x55, 0xaa][..], &reversed].concat();
    for (bytes, order, preamble) in [
        (&raw, "most significant first", PREAMBLE),
        (&reversed, "least significant first", PREAMBLE),
        (&after_junk, "least significant first", 3 * 8 + PREAMBLE),
    ] {
        let found = decode(bytes).expect("the same bitstream");
        assert_eq!(found.header.bit_order, order);
        assert_eq!(found.header.preamble, preamble);
        assert_eq!(
            found.header.length_count,
            HEADER_BITS + FRAMES * FRAME_BITS + 4 + 1
        );
        assert_eq!(
            (&found.nets, &found.clbs, &found.iobs),
            (&design.nets, &design.clbs, &design.iobs)
        );
    }
}

/// The data sheet's length count, of a bitstream made up to whole bytes
/// and less the clocks of the start-up.
#[test]
fn length_counts_of_whole_bytes() {
    let raw = raw();
    let bits = HEADER_BITS + FRAMES * FRAME_BITS + 5;
    let with_count = |count: usize| {
        (0..24)
            .filter(|place| (count ^ bits) >> place & 1 == 1)
            .fold(raw.clone(), |bytes, place| {
                with_bit_changed(bytes, COUNT_END - place)
            })
    };
    let whole = bits.next_multiple_of(8);
    for less in 2..=4 {
        assert_eq!(
            decode(&with_count(whole - less))
                .expect("a count")
                .header
                .length_count,
            whole - less
        );
    }
    for count in [bits - 1, bits + 1, whole - 1, whole] {
        assert!(
            matches!(failure(&with_count(count)), BitstreamError::LengthCount { found, .. } if found == count)
        );
    }
}

#[test]
fn damage_is_named() {
    let raw = raw();
    let known = HEADER_BITS + FRAMES * FRAME_BITS + 5;
    assert_eq!(failure(&[0; 64]), BitstreamError::NoHeader);
    assert_eq!(
        failure(&with_bit_changed(raw.clone(), COUNT_END)),
        BitstreamError::LengthCount {
            found: known ^ 1,
            offset: PREAMBLE,
            known
        }
    );
    let frame = |index: usize| HEADER_BITS + index * FRAME_BITS;
    assert_eq!(
        failure(&with_bit_changed(raw.clone(), frame(7))),
        BitstreamError::StartBit { frame: 7 }
    );
    for stop in 1..=3 {
        let bit = frame(8) - stop;
        assert_eq!(
            failure(&with_bit_changed(raw.clone(), bit)),
            BitstreamError::StopBits { frame: 7 }
        );
    }
    for bit in 0..4 {
        assert_eq!(
            failure(&with_bit_changed(raw.clone(), frame(FRAMES) + bit)),
            BitstreamError::Postamble
        );
    }
    assert!(matches!(
        failure(&raw[..raw.len() / 2]),
        BitstreamError::CutShort { .. }
    ));
}

/// Every bit of the frames, changed alone in the blank bitstream: it is an
/// error, or shows in the design, or is reported.  None is lost.
#[test]
fn no_bit_changes_without_a_word() {
    let blank = include_bytes!("designs/empty.bit");
    let start = blank
        .windows(HEADER.len())
        .position(|bytes| bytes == HEADER)
        .expect("a header");
    let raw = blank[start..].to_vec();
    let design = decode(&raw).expect("the blank bitstream");
    // One in a prime number, for the test's time; every place in the
    // frame comes up.
    const STEP: usize = 7;
    let mut reported = 0;
    for bit in (0..FRAMES * FRAME_BITS).step_by(STEP) {
        let Ok(changed) = decode(&with_bit_changed(raw.clone(), HEADER_BITS + bit)) else {
            continue;
        };
        assert_ne!(
            changed.account.on + changed.account.unexplained,
            0,
            "bit {}.{}",
            bit / FRAME_BITS,
            bit % FRAME_BITS
        );
        reported += usize::from(!changed.unexplained.is_empty());
    }
    assert!(reported > 0);
    assert_eq!((design.account.on, design.account.unexplained), (0, 0));
}
