//! The packages' pins, which XACT gave, against the data sheet's pinouts
//! ("XC3000 Series Field Programmable Gate Arrays", Version 3.1, 7-67,
//! 7-69 and 7-70).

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
/// The PG132's I/O pins in the table's order, which is the die's: from
/// `TCLKIN`'s, `PAD96`, down to `PAD1`.
#[rustfmt::skip]
const PG132_IO: [&str; PADS] = [
    "C3", "B2", "B3", "B4", "C5", "A4", "B5", "C6", "A5", "B6", "A6", "B7",
    "A7", "B8", "A8", "A9", "B9", "C9", "A10", "B10", "C10", "B11", "B12", "C12",
    "C13", "B14", "C14", "E12", "D13", "D14", "F12", "E14", "F13", "F14", "G13", "G14",
    "H14", "H13", "J14", "J13", "K14", "J12", "K13", "L13", "K12", "M14", "N14", "M13",
    "M12", "P13", "N12", "P12", "N11", "M10", "N10", "P10", "M9", "N9", "N8", "P7",
    "N7", "P6", "M6", "N5", "P4", "P3", "M5", "N4", "P2", "N3", "N2", "M3",
    "M2", "N1", "M1", "K3", "L2", "L1", "K2", "J3", "K1", "J2", "H1", "H2",
    "G2", "G1", "F2", "E1", "F3", "E2", "D1", "D2", "E3", "C1", "B1", "C2",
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

#[test]
fn every_pad_of_the_pin_grid_is_where_the_data_sheet_has_it() {
    for part in [Part::Xc3042, Part::Xc3042A] {
        let design = Design::decode(EMPTY, part, Package::Pg132).expect("the blank bitstream");
        let found: Vec<&str> = design
            .pad_pins
            .iter()
            .rev()
            .map(|(_, pin)| pin.as_str())
            .collect();
        assert_eq!(found, PG132_IO, "{part}");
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
