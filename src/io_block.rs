//! An I/O block, from its options (data sheet, 7-7 and 7-8).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::decode::Decoded;

pub(crate) const INPUTS: [&str; 4] = ["O", "T", "OK", "IK"];
pub(crate) const OUTPUTS: [&str; 2] = ["I", "Q"];

/// What a block's input storage is, when it is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Storage {
    #[serde(rename = "flip-flop")]
    FlipFlop,
    #[serde(rename = "latch")]
    Latch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    /// Whether anything takes the pad's own level.
    pub direct: bool,
    /// Whether the flip-flop or latch is used.
    pub registered: bool,
    pub storage: Storage,
    /// Whether that line is inverted, when it is used.
    pub clock_invert: Option<bool>,
    /// The die-edge line that clocks the block's input, when it is used.
    pub clock_line: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    /// Whether the block drives its pad at all.
    pub enabled: bool,
    pub registered: bool,
    pub invert: bool,
    pub fast: bool,
    /// Whether T turns the output on and off.
    pub three_state: bool,
    pub three_state_invert: bool,
    /// Whether that line is inverted, when it is used.
    pub clock_invert: Option<bool>,
    /// The die-edge line that clocks the block's output, when it is used.
    pub clock_line: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IoBlock {
    /// The package's pin, or the name XACT gives a pad with none, `U3`.
    pub pin: String,
    pub bonded: bool,
    pub input: Input,
    pub output: Output,
    pub pullup: bool,
    /// The dedicated clock input the pad is also: `TCLKIN` or `BCLKIN`.
    /// It is in use if a net has it, as `TCLKIN.I`.
    pub dedicated_clock: Option<String>,
    /// The net on each pin in use, by its place among the nets; none if
    /// the pin is in use with no driver.
    pub pins: BTreeMap<String, Option<usize>>,
}

impl IoBlock {
    /// The block of `pad`.  `is_used` says whether a pin's connection is
    /// on, and `line` which line is on it.
    pub(crate) fn read(
        decoded: &Decoded<'_>,
        pad: &str,
        pin: Option<&str>,
        is_used: impl Fn(&str) -> bool,
        line: impl Fn(&str) -> Option<String>,
    ) -> Self {
        let setting = |element: &str| decoded.setting(&format!("{pad}.{element}"));
        let is_set = |element: &str| decoded.is_set(&format!("{pad}.{element}"));
        let sense = |line: &Option<String>| {
            line.as_ref()
                .map(|line| decoded.is_set(&format!("{line}.not")))
        };
        let three_state = is_used("T");
        let enabled = three_state || setting("control") == Some("output");
        let out_registered = enabled && setting("O.register") == Some("on");
        let flip_flop = setting("input") == Some("flip-flop");
        let in_registered = is_used("Q") || flip_flop;
        let (in_line, out_line) = (
            in_registered.then(|| line("IK")),
            out_registered.then(|| line("OK")),
        );
        let (in_line, out_line) = (in_line.flatten(), out_line.flatten());
        Self {
            pin: pin.unwrap_or(pad).to_owned(),
            bonded: pin.is_some(),
            input: Input {
                direct: is_used("I"),
                registered: in_registered,
                storage: if flip_flop {
                    Storage::FlipFlop
                } else {
                    Storage::Latch
                },
                clock_invert: sense(&in_line),
                clock_line: in_line,
            },
            output: Output {
                enabled,
                registered: out_registered,
                invert: is_set("O.not"),
                fast: is_set("fast"),
                three_state,
                three_state_invert: is_set("T.not"),
                clock_invert: sense(&out_line),
                clock_line: out_line,
            },
            pullup: !enabled && setting("control") == Some("pullup"),
            dedicated_clock: None,
            pins: BTreeMap::new(),
        }
    }

    /// Whether the block uses one of its input pins.
    pub(crate) fn uses(&self, pin: &str) -> bool {
        match pin {
            "O" => self.output.enabled,
            "T" => self.output.three_state,
            "OK" => self.output.registered,
            _ => self.input.registered,
        }
    }
}
