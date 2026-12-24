//! The packages' pins, which XACT gave, against the data sheet's pinouts
//! ("XC3000 Series Field Programmable Gate Arrays", Version 3.1, 7-67 and
//! 7-69).

use std::collections::BTreeSet;

use xc3000_decode::design::Design;
use xc3000_decode::part::{Package, Part};

const EMPTY: &[u8] = include_bytes!("designs/empty.bit");
const PADS: usize = 96;
/// The pins that are not I/O blocks.
const PC84_FIXED: [usize; 10] = [1, 12, 22, 31, 32, 43, 54, 55, 64, 74];
const PQ100_FIXED: [usize; 18] = [
    2, 3, 4, 16, 27, 28, 29, 41, 52, 53, 54, 55, 66, 77, 78, 79, 80, 91,
];
/// Pins with a function of their own, in each package: M2, HDC, LDC,
/// INIT, XTL2, D7, XTL1, D6 to D0, CS0, CS1, RDY/BUSY, DOUT, A0 to A15
/// and TCLKIN.
const SAME_FUNCTION: [(usize, usize); 35] = [
    (33, 56),
    (34, 57),
    (36, 59),
    (42, 65),
    (53, 76),
    (56, 81),
    (57, 82),
    (58, 83),
    (60, 87),
    (61, 88),
    (62, 89),
    (65, 92),
    (66, 93),
    (67, 94),
    (70, 98),
    (71, 99),
    (72, 100),
    (73, 1),
    (75, 5),
    (76, 6),
    (77, 8),
    (78, 9),
    (81, 12),
    (82, 13),
    (83, 14),
    (84, 15),
    (2, 17),
    (3, 18),
    (4, 19),
    (5, 20),
    (8, 23),
    (9, 24),
    (10, 25),
    (11, 26),
    (13, 30),
];

/// Each pad's pin number, in the order of the pads.
fn pins(part: Part, package: Package) -> Vec<Option<usize>> {
    let design = Design::decode(EMPTY, part, package).expect("the blank bitstream");
    design
        .pad_pins
        .iter()
        .map(|(_, pin)| pin.strip_prefix('P').and_then(|number| number.parse().ok()))
        .collect()
}

#[test]
fn every_io_pin_is_a_pad() {
    for part in [Part::Xc3042, Part::Xc3042A] {
        for (package, count, fixed) in [
            (Package::Pc84, 84, &PC84_FIXED[..]),
            (Package::Pq100, 100, &PQ100_FIXED[..]),
        ] {
            let pins = pins(part, package);
            assert_eq!(pins.len(), PADS);
            let found: BTreeSet<usize> = pins.into_iter().flatten().collect();
            let wanted: BTreeSet<usize> = (1..=count).filter(|pin| !fixed.contains(pin)).collect();
            assert_eq!(found, wanted, "{part} {package}");
        }
    }
}

/// Pads are numbered the way pin numbers fall around each package, so each
/// package's pins, in the pads' order, fall by one or skip pins with no
/// pad, and pass 1 once.
#[test]
fn pins_go_around_the_package_in_order() {
    for package in [Package::Pc84, Package::Pq100] {
        let found: Vec<usize> = pins(Part::Xc3042, package).into_iter().flatten().collect();
        let rises = found.windows(2).filter(|pair| pair[1] > pair[0]).count();
        assert_eq!(rises, 1, "{package}: {found:?}");
    }
}

#[test]
fn pins_of_one_function_are_one_pad() {
    let (pc84, pq100) = (
        pins(Part::Xc3042, Package::Pc84),
        pins(Part::Xc3042, Package::Pq100),
    );
    for (first, second) in SAME_FUNCTION {
        let pad = pc84
            .iter()
            .position(|&pin| pin == Some(first))
            .expect("a pad");
        assert_eq!(
            pq100[pad],
            Some(second),
            "PAD{}, P{first} of the PC84",
            pad + 1
        );
    }
}
