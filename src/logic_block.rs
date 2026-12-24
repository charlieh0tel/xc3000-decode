//! A logic block, from its options (data sheet, 7-9 and 7-10).

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::decode::Decoded;
use crate::equation::{depends_on, equation};

const TABLE_BITS: usize = 16;
/// The place of the input that merges the two functions, in the table of
/// both.
const SELECT_PLACE: usize = 4;
const SELECT: &str = "E";

/// Which functions a block makes (Figure 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Mode {
    /// Two functions of four inputs.
    #[serde(rename = "FG")]
    Two,
    /// One function of five.
    #[serde(rename = "F")]
    One,
    /// Two functions of four inputs, and E to choose between them.  A
    /// bitstream does not tell this from `One` unless the functions'
    /// inputs differ.
    #[serde(rename = "FGM")]
    Merged,
}

/// Something for each of the two functions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Functions<T> {
    #[serde(rename = "F")]
    pub f: T,
    #[serde(rename = "G")]
    pub g: T,
}

/// Something for each of the two outputs, or their flip-flops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outputs<T> {
    #[serde(rename = "X")]
    pub x: T,
    #[serde(rename = "Y")]
    pub y: T,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogicBlock {
    pub mode: Mode,
    /// The function tables in hexadecimal: bit `i` is the value where
    /// input `j` is bit `j` of `i`.
    pub lut: Functions<String>,
    /// Each table's inputs, the first input 0.
    pub lut_inputs: Functions<Vec<String>>,
    /// The functions in XACT's notation; in mode F, `f` alone.
    pub equations: Functions<Option<String>>,
    /// What each flip-flop takes.
    pub data: Outputs<String>,
    /// What each output is.
    pub outputs: Outputs<String>,
    /// Whether each flip-flop is used: by its output or by a function.
    pub flip_flops: Outputs<bool>,
    pub enable_clock: bool,
    pub direct_reset: bool,
    pub clock_invert: bool,
    /// The net on each pin in use, by its place among the nets; none if
    /// the pin is in use with no driver.
    pub pins: BTreeMap<String, Option<usize>>,
}

/// One function generator as the options set it.
struct Generator {
    table: Vec<bool>,
    inputs: Vec<&'static str>,
}

impl Generator {
    fn read(decoded: &Decoded<'_>, tile: &str, name: &str) -> Self {
        let table = (0..TABLE_BITS)
            .map(|bit| decoded.is_set(&format!("{tile}.{name}[{bit}]")))
            .collect();
        let input = |slot: usize| match decoded.setting(&format!("{tile}.{name}{slot}")) {
            Some("B") => "B",
            Some("C") => "C",
            Some("D") => "D",
            Some("QX") => "QX",
            Some("QY") => "QY",
            _ => "E",
        };
        Self {
            table,
            inputs: vec!["A", input(1), input(2), input(3)],
        }
    }

    fn uses(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.inputs
            .iter()
            .enumerate()
            .filter(|&(place, _)| depends_on(&self.table, place))
            .map(|(_, &name)| name)
    }

    fn hexadecimal(&self) -> String {
        let value = self
            .table
            .iter()
            .rev()
            .fold(0_u32, |value, &bit| value << 1 | u32::from(bit));
        format!("{value:04x}")
    }

    fn equation(&self) -> String {
        equation(&self.table, &self.inputs)
    }

    fn input_names(&self) -> Vec<String> {
        self.inputs.iter().map(|&name| name.to_owned()).collect()
    }
}

impl LogicBlock {
    /// The block at `tile`, and which of its input pins it uses.
    pub(crate) fn read(decoded: &Decoded<'_>, tile: &str) -> (Self, BTreeSet<&'static str>) {
        let setting = |element: &str| decoded.setting(&format!("{tile}.{element}"));
        let is_set = |element: &str| decoded.is_set(&format!("{tile}.{element}"));
        let (f, g) = (
            Generator::read(decoded, tile, "F"),
            Generator::read(decoded, tile, "G"),
        );
        let mode = match setting("mode") {
            Some("merged") if f.inputs == g.inputs => Mode::One,
            Some("merged") => Mode::Merged,
            _ => Mode::Two,
        };
        // XACT's name for each function's result.
        let result = |own: &'static str| match mode {
            Mode::Two => own,
            Mode::One => "F",
            Mode::Merged => "M",
        };
        let whole = [f.table.clone(), g.table.clone()].concat();
        let whole_inputs = [f.inputs.as_slice(), &[SELECT]].concat();

        let mut used: BTreeSet<&'static str> = match mode {
            Mode::Two | Mode::Merged => f.uses().chain(g.uses()).collect(),
            Mode::One => whole_inputs
                .iter()
                .enumerate()
                .filter(|&(place, _)| depends_on(&whole, place))
                .map(|(_, &name)| name)
                .collect(),
        };
        if mode == Mode::Merged && depends_on(&whole, SELECT_PLACE) {
            used.insert(SELECT);
        }
        let choose = |element: &str, own: &'static str| match setting(element) {
            Some("DI") => "DI",
            Some("F") => result("F"),
            Some("G") => result("G"),
            _ => result(own),
        };
        let data = Outputs {
            x: choose("DX", "F"),
            y: choose("DY", "G"),
        };
        let registered = Outputs {
            x: setting("X") == Some("QX"),
            y: setting("Y") == Some("QY"),
        };
        let flip_flops = Outputs {
            x: used.remove("QX"),
            y: used.remove("QY"),
        };
        let controls = [
            ("DI", data.x == "DI" || data.y == "DI"),
            ("EC", is_set("EC")),
            ("RD", is_set("RD")),
        ];
        used.extend(
            controls
                .iter()
                .filter(|&&(_, on)| on)
                .map(|&(name, _)| name),
        );

        let block = Self {
            mode,
            lut: Functions {
                f: f.hexadecimal(),
                g: g.hexadecimal(),
            },
            lut_inputs: Functions {
                f: f.input_names(),
                g: g.input_names(),
            },
            equations: match mode {
                Mode::One => Functions {
                    f: Some(equation(&whole, &whole_inputs)),
                    g: None,
                },
                Mode::Two | Mode::Merged => Functions {
                    f: Some(f.equation()),
                    g: Some(g.equation()),
                },
            },
            data: Outputs {
                x: data.x.to_owned(),
                y: data.y.to_owned(),
            },
            outputs: Outputs {
                x: if registered.x { "QX" } else { result("F") }.to_owned(),
                y: if registered.y { "QY" } else { result("G") }.to_owned(),
            },
            flip_flops,
            enable_clock: is_set("EC"),
            direct_reset: is_set("RD"),
            clock_invert: is_set("K.not"),
            pins: BTreeMap::new(),
        };
        (block, used)
    }

    /// Whether an output is its flip-flop's.
    pub(crate) fn is_registered(&self, output: &str) -> bool {
        match output {
            "X" => self.outputs.x == "QX",
            _ => self.outputs.y == "QY",
        }
    }
}
