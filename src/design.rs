//! The whole design: its blocks, and the nets its connections make.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::Serialize;

use crate::Error;
use crate::bitstream::{BitOrder, Bitstream};
use crate::decode::{Account, Decoded, Unexplained};
use crate::io_block::{self, IoBlock};
use crate::logic_block::LogicBlock;
use crate::part::{Package, Part};
use crate::table::{Record, Sets, Table, is_line};

/// The clock buffers, the pads' dedicated inputs to them, and the names
/// those have as sources.
const CLOCKS: [(&str, &str); 2] = [("GCLK", "TCLKIN"), ("ACLK", "BCLKIN")];
/// The options of the whole part, as the table names them.
const OPTIONS: [&str; 6] = [
    "input",
    "done-pullup",
    "readback",
    "done",
    "reset",
    "oscillator",
];

/// A net, by the pins it joins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Net {
    pub id: usize,
    /// The pin that drives it, the first if several do.
    pub name: String,
    pub sources: Vec<String>,
    /// The pins in use that it drives.
    pub destinations: Vec<String>,
    /// The pins connected to it that their blocks do not use, as
    /// `MakeBits`'s tie option connects them.
    pub tied: Vec<String>,
    /// The connections that are on that make it, by XACT's names: but a
    /// switch matrix's pair, `BC.20.1.4 BC.20.1.9` to XACT, is
    /// `BC.20.1.4-9`.
    pub connections: Vec<String>,
}

impl Net {
    fn empty() -> Self {
        Self {
            id: 0,
            name: String::new(),
            sources: Vec::new(),
            destinations: Vec::new(),
            tied: Vec::new(),
            connections: Vec::new(),
        }
    }
}

/// A clock buffer, 3-state buffer or pull-up, by the nets on its pins.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Pins {
    pub pins: BTreeMap<String, Option<usize>>,
}

/// A pin named for what is wrong with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PinNote {
    pub pin: String,
}

/// An output that drives no pin in use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unloaded {
    pub pin: String,
    /// The pins connected to it that their blocks do not use.
    pub tied: Vec<String>,
    /// As a net's.
    pub connections: Vec<String>,
}

/// Connections that are on that nothing drives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Undriven {
    /// The pins they reach, in use or not.
    pub pins: Vec<String>,
    pub connections: Vec<String>,
}

/// What wrote the design, for the reader of the JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Decoder {
    pub url: String,
    /// The commit it was built from, `-dirty` if from a changed checkout;
    /// `v` and the version if from none.
    pub commit: String,
}

/// How the bitstream was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Header {
    pub bit_order: String,
    /// Where the preamble starts, in bits from the start of the input.
    pub preamble: usize,
    pub length_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Design {
    pub part: String,
    pub package: String,
    pub rows: usize,
    pub columns: usize,
    pub decoder: Decoder,
    pub header: Header,
    pub options: BTreeMap<String, String>,
    /// The logic blocks that are not as in the blank bitstream, or have a
    /// connection.
    pub clbs: BTreeMap<String, LogicBlock>,
    /// The I/O blocks, likewise, in the order of the pads.
    #[serde(serialize_with = "in_order")]
    pub iobs: Vec<(String, IoBlock)>,
    /// The clock buffers in use, the global one first.
    #[serde(serialize_with = "in_order")]
    pub clocks: Vec<(String, Pins)>,
    pub tribufs: BTreeMap<String, Pins>,
    pub pullups: BTreeMap<String, Pins>,
    pub nets: Vec<Net>,
    /// Pins in use that no output reaches.
    pub unrouted: Vec<PinNote>,
    /// Outputs with a connection on that reach no pin in use.
    pub unloaded: Vec<Unloaded>,
    /// Connections that are on that reach no output.
    pub undriven: Vec<Undriven>,
    /// Every pad's package pin, or for one with none the name XACT gives
    /// it, `U3`.
    #[serde(serialize_with = "in_order")]
    pub pad_pins: Vec<(String, String)>,
    /// Bits that are on that no record of the table explains.
    pub unexplained: Vec<Unexplained>,
    /// Everything about the decode that its reader should know.
    pub messages: Vec<String>,
    /// Always empty: this decoder follows a net to its end.
    pub truncated_traces: Vec<String>,
    pub account: Account,
}

/// Writes pairs as a JSON object in their order.
fn in_order<S: serde::Serializer, T: Serialize>(
    pairs: &[(String, T)],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_map(pairs.iter().map(|(name, value)| (name, value)))
}

/// The nodes connections join, and which are joined.
struct Nodes<'table> {
    places: HashMap<&'table str, usize>,
    joined: Sets,
}

impl<'table> Nodes<'table> {
    fn new(table: &'table Table) -> Self {
        let mut places = HashMap::new();
        let ends = table
            .entries
            .iter()
            .filter_map(|entry| match &entry.record {
                Record::Wire { from, to, .. } => Some([from, to]),
                Record::Pass { first, second, .. } => Some([first, second]),
                Record::Set { .. } => None,
            });
        for node in ends
            .chain(table.fixed.iter().map(|(from, to)| [from, to]))
            .flatten()
        {
            let next = places.len();
            places.entry(node.as_str()).or_insert(next);
        }
        let joined = Sets::new(places.len());
        Self { places, joined }
    }

    fn join(&mut self, first: &str, second: &str) {
        self.joined.join(self.places[first], self.places[second]);
    }
}

/// The blocks being read, with what is known of their connections.
struct Reader<'table> {
    table: &'table Table,
    decoded: Decoded<'table>,
    /// The node each driven pin and clock line takes, a multiplexer's
    /// default input included.
    from: HashMap<&'table str, &'table str>,
    /// The outputs with a connection on.
    drives: HashSet<&'table str>,
}

impl<'table> Reader<'table> {
    fn new(table: &'table Table, bitstream: &Bitstream) -> Self {
        let decoded = Decoded::new(table, bitstream);
        let mut from = HashMap::new();
        let mut drives = HashSet::new();
        for &index in table.defaults.values() {
            if let Record::Wire { from: node, to, .. } = &table.entries[index].record {
                from.insert(to.as_str(), node.as_str());
            }
        }
        for entry in &decoded.connections {
            if let Record::Wire { from: node, to, .. } = &entry.record {
                from.insert(to, node);
                drives.insert(node.as_str());
            }
        }
        Self {
            table,
            decoded,
            from,
            drives,
        }
    }

    /// Whether a connection to or from a pin is on.
    fn is_connected(&self, pin: &str) -> bool {
        self.decoded.driven.contains(pin) || self.drives.contains(pin)
    }

    fn logic_block(&self, tile: &str) -> (LogicBlock, BTreeSet<String>) {
        let (mut block, uses) = LogicBlock::read(&self.decoded, tile);
        let mut used: BTreeSet<String> = uses.into_iter().map(str::to_owned).collect();
        for output in ["X", "Y"] {
            if self.drives.contains(format!("{tile}.{output}").as_str()) {
                if block.is_registered(output) {
                    match output {
                        "X" => block.flip_flops.x = true,
                        _ => block.flip_flops.y = true,
                    }
                }
                used.insert(output.to_owned());
            }
        }
        if block.flip_flops.x || block.flip_flops.y {
            used.insert("K".to_owned());
        }
        (block, used)
    }

    fn io_block(&self, pad: &str, pin: Option<&str>) -> (IoBlock, BTreeSet<String>) {
        let line = |input: &str| {
            let node = self.from.get(format!("{pad}.{input}").as_str())?;
            Some(line_name(node).to_owned())
        };
        let connected = |pin: &str| self.is_connected(&format!("{pad}.{pin}"));
        let block = IoBlock::read(&self.decoded, pad, pin, connected, line);
        let inputs = io_block::INPUTS.iter().filter(|input| block.uses(input));
        let outputs = io_block::OUTPUTS.iter().filter(|output| connected(output));
        let used = inputs.chain(outputs).map(|&pin| pin.to_owned()).collect();
        (block, used)
    }

    /// The names of the blocks whose pins the table's connections name, by
    /// the name's start.
    fn blocks(&self, prefix: &str) -> BTreeSet<&'table str> {
        let nodes = self
            .table
            .entries
            .iter()
            .filter_map(|entry| match &entry.record {
                Record::Wire { from, to, .. } => Some([from, to]),
                Record::Pass { .. } | Record::Set { .. } => None,
            });
        nodes
            .flatten()
            .filter(|node| node.starts_with(prefix))
            .filter_map(|node| node.rsplit_once('.').map(|(block, _)| block))
            .collect()
    }
}

/// XACT's name for a pad with no pin.
fn unbonded(pad: &str) -> String {
    pad.replace("PAD", "U")
}

/// A line's name without its segment.
fn line_name(node: &str) -> &str {
    node.split_once('/').map_or(node, |(line, _)| line)
}

/// Whether a pin drives the net it is on.
fn is_source(pin: &str) -> bool {
    match pin.rsplit_once('.') {
        Some((block, name)) if block.starts_with("TCLKIN") || block.starts_with("BCLKIN") => {
            name == "I"
        }
        Some((block, name)) if block.starts_with("PAD") => io_block::OUTPUTS.contains(&name),
        Some((block, name))
            if ["TBUF", "PU", "GCLK", "ACLK", "OSC"]
                .iter()
                .any(|kind| block.starts_with(kind)) =>
        {
            name == "O"
        }
        Some((_, name)) => matches!(name, "X" | "Y"),
        None => false,
    }
}

/// The order of a net's sources, and of nets: what a pull-up is on is
/// named for what else drives it.
fn source_order(pin: &str) -> (bool, Vec<Result<usize, String>>) {
    (pin.starts_with("PU."), natural(pin))
}

/// A name as its words and numbers, so that PAD9 comes before PAD10.
fn natural(name: &str) -> Vec<Result<usize, String>> {
    let mut words: Vec<Result<usize, String>> = Vec::new();
    let mut rest = name;
    while !rest.is_empty() {
        let digits = rest.starts_with(|character: char| character.is_ascii_digit());
        let end = rest
            .find(|character: char| character.is_ascii_digit() != digits)
            .unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        words.push(word.parse().map_err(|_| word.to_owned()));
        rest = after;
    }
    words
}

impl Design {
    /// Decodes a bitstream.
    ///
    /// # Errors
    ///
    /// When the bitstream's framing is wrong ([`Error::Bitstream`]).  Bits
    /// that no table explains are not an error, but are in
    /// [`unexplained`](Self::unexplained) and a message.
    pub fn decode(bytes: &[u8], part: Part, package: Package) -> Result<Self, Error> {
        let bitstream = Bitstream::parse(bytes, part.format())?;
        Ok(Self::read(Table::of(part)?, &bitstream, part, package))
    }

    /// Decodes a bitstream of either part: as the XC3042's if that
    /// explains every bit, else as whichever explains more.
    ///
    /// # Errors
    ///
    /// As [`decode`](Self::decode).
    pub fn decode_any(bytes: &[u8], package: Package) -> Result<Self, Error> {
        let first = Self::decode(bytes, Part::Xc3042, package)?;
        if first.account.unexplained == 0 {
            return Ok(first);
        }
        let second = Self::decode(bytes, Part::Xc3042A, package)?;
        Ok(if second.account.unexplained < first.account.unexplained {
            second
        } else {
            first
        })
    }

    fn read(table: &Table, bitstream: &Bitstream, part: Part, package: Package) -> Self {
        let reader = Reader::new(table, bitstream);
        let (rows, columns) = part.array();
        let letters = |count: usize| ('A'..='Z').take(count);

        // Each block, and its pins in use.
        let mut in_use: BTreeSet<String> = BTreeSet::new();
        let mut claim = |block: &str, pins: &BTreeSet<String>| {
            in_use.extend(pins.iter().map(|pin| format!("{block}.{pin}")));
        };
        let mut clbs = Vec::new();
        for tile in letters(rows)
            .flat_map(|row| letters(columns).map(move |column| format!("{row}{column}")))
        {
            let (block, used) = reader.logic_block(&tile);
            claim(&tile, &used);
            clbs.push((tile, block, used));
        }
        let mut iobs = Vec::new();
        for (pad, pins) in &table.pads {
            let (mut block, used) = reader.io_block(pad, pins[package.column()].as_deref());
            if !block.bonded {
                block.pin = unbonded(pad);
            }
            claim(pad, &used);
            iobs.push((pad.clone(), block, used));
        }
        let pin_set = |names: &[&str]| {
            names
                .iter()
                .map(|&name| name.to_owned())
                .collect::<BTreeSet<String>>()
        };
        let mut tribufs = Vec::new();
        for name in reader.blocks("TBUF.") {
            if reader.decoded.driven.contains(format!("{name}.T").as_str()) {
                let used = pin_set(&["I", "T", "O"]);
                claim(name, &used);
                tribufs.push((name.to_owned(), used));
            }
        }
        let mut pullups = Vec::new();
        for name in reader.blocks("PU.") {
            if reader.is_connected(&format!("{name}.O")) {
                let used = pin_set(&["O"]);
                claim(name, &used);
                pullups.push((name.to_owned(), used));
            }
        }
        for name in ["OSC.O", "TCLKIN.I", "BCLKIN.I"] {
            if reader.is_connected(name) {
                in_use.insert(name.to_owned());
            }
        }

        let mut nets = Nets::new(&reader, &in_use);
        // A clock buffer is in use if its output reaches a pin that is.
        let mut clocks = Vec::new();
        for (name, _) in CLOCKS {
            let (input, output) = (format!("{name}.I"), format!("{name}.O"));
            if nets.reaches(&output, &in_use) {
                in_use.insert(input);
                in_use.insert(output);
                clocks.push((name.to_owned(), pin_set(&["I", "O"])));
            }
        }
        nets = Nets::new(&reader, &in_use);
        let (nets, notes, net_of) = nets.finish(&reader, &in_use);
        let pins_of = |block: &str, used: &BTreeSet<String>| -> BTreeMap<String, Option<usize>> {
            let pins: BTreeMap<String, Option<usize>> = used
                .iter()
                .map(|pin| (pin.clone(), net_of.get(&format!("{block}.{pin}")).copied()))
                .collect();
            // A block configured but connected to nothing has no pins.
            let is_connected = |pin: &String| reader.is_connected(&format!("{block}.{pin}"));
            if pins.values().any(Option::is_some) || pins.keys().any(is_connected) {
                pins
            } else {
                BTreeMap::new()
            }
        };
        let with_pins = |blocks: Vec<(String, BTreeSet<String>)>| -> Vec<(String, Pins)> {
            blocks
                .into_iter()
                .map(|(name, used)| {
                    let pins = pins_of(&name, &used);
                    (name, Pins { pins })
                })
                .collect()
        };

        let changed = reader.decoded.changed_blocks();
        let mut unconnected: HashSet<String> = HashSet::new();
        let clbs = clbs
            .into_iter()
            .filter(|(tile, _, used)| changed.contains(tile.as_str()) || !used.is_empty())
            .map(|(tile, block, used)| {
                let pins = pins_of(&tile, &used);
                if pins.is_empty() {
                    unconnected.insert(tile.clone());
                }
                (tile, LogicBlock { pins, ..block })
            })
            .collect();
        let dedicated = |pad: &str| {
            let is_pads = |clock: &str| {
                table
                    .dedicated
                    .get(clock)
                    .is_some_and(|dedicated| dedicated == pad)
            };
            CLOCKS
                .iter()
                .find(|&&(clock, _)| is_pads(clock))
                .map(|&(_, input)| input)
        };
        let iobs = iobs
            .into_iter()
            .map(|(pad, block, used)| {
                let dedicated_clock = dedicated(&pad).map(str::to_owned);
                let pins = pins_of(&pad, &used);
                if pins.is_empty() {
                    unconnected.insert(pad.clone());
                }
                (
                    pad,
                    IoBlock {
                        pins,
                        dedicated_clock,
                        ..block
                    },
                )
            })
            .filter(|(pad, block)| {
                let clock = block.dedicated_clock.as_ref();
                changed.contains(pad.as_str())
                    || !block.pins.is_empty()
                    || clock.is_some_and(|input| reader.is_connected(&format!("{input}.I")))
            })
            .collect();
        let is_connected = |note: &PinNote| {
            note.pin
                .rsplit_once('.')
                .is_none_or(|(block, _)| !unconnected.contains(block))
        };
        let unrouted: Vec<PinNote> = notes.unrouted.into_iter().filter(is_connected).collect();
        let messages = messages(&reader.decoded, &unrouted);

        Self {
            part: part.to_string(),
            package: package.to_string(),
            rows,
            columns,
            decoder: Decoder {
                url: env!("CARGO_PKG_REPOSITORY").to_owned(),
                commit: env!("XC3000_DECODE_COMMIT").to_owned(),
            },
            header: Header {
                bit_order: match bitstream.order() {
                    BitOrder::MostSignificantFirst => "most significant first",
                    BitOrder::LeastSignificantFirst => "least significant first",
                }
                .to_owned(),
                preamble: bitstream.preamble(),
                length_count: bitstream.length_count(),
            },
            options: OPTIONS
                .iter()
                .filter_map(|&name| {
                    Some((name.to_owned(), reader.decoded.setting(name)?.to_owned()))
                })
                .collect(),
            clbs,
            iobs,
            clocks: with_pins(clocks),
            tribufs: with_pins(tribufs).into_iter().collect(),
            pullups: with_pins(pullups).into_iter().collect(),
            nets,
            unrouted,
            unloaded: notes.unloaded,
            undriven: notes.undriven,
            pad_pins: table
                .pads
                .iter()
                .map(|(pad, pins)| {
                    (
                        pad.clone(),
                        pins[package.column()]
                            .clone()
                            .unwrap_or_else(|| unbonded(pad)),
                    )
                })
                .collect(),
            unexplained: reader.decoded.unexplained.clone(),
            messages,
            truncated_traces: Vec::new(),
            account: reader.decoded.account.clone(),
        }
    }
}

fn messages(decoded: &Decoded<'_>, unrouted: &[PinNote]) -> Vec<String> {
    let unexplained = decoded.unexplained.iter().map(|found| {
        format!(
            "bits {} are on, and nothing explains them; near {}",
            found.bits.join(" "),
            found.near.join(", ")
        )
    });
    let undriven = unrouted
        .iter()
        .map(|note| format!("{} is in use and nothing drives it", note.pin));
    unexplained.chain(undriven).collect()
}

/// Pins with only one end of a net.
struct Notes {
    unrouted: Vec<PinNote>,
    unloaded: Vec<Unloaded>,
    undriven: Vec<Undriven>,
}

/// The nets the connections make among the pins in use.
struct Nets<'table> {
    nodes: Nodes<'table>,
}

impl<'table> Nets<'table> {
    fn new(reader: &Reader<'table>, in_use: &BTreeSet<String>) -> Self {
        let mut nodes = Nodes::new(reader.table);
        for entry in &reader.decoded.connections {
            if let Record::Wire { from, to, .. }
            | Record::Pass {
                first: from,
                second: to,
                ..
            } = &entry.record
            {
                nodes.join(from, to);
            }
        }
        // A multiplexer's default input is on when what it feeds is in use:
        // a pin, or a clock line.
        for (&to, &from) in &reader.from {
            if is_line(to) || in_use.contains(to) {
                nodes.join(from, to);
            }
        }
        for (from, to) in &reader.table.fixed {
            if in_use.contains(from) {
                nodes.join(from, to);
            }
        }
        Self { nodes }
    }

    fn set_of(&mut self, node: &str) -> Option<usize> {
        let &place = self.nodes.places.get(node)?;
        Some(self.nodes.joined.find(place))
    }

    /// Whether an output reaches any of the pins.
    fn reaches(&mut self, output: &str, pins: &BTreeSet<String>) -> bool {
        let net = self.set_of(output);
        pins.iter()
            .any(|pin| !is_source(pin) && self.set_of(pin) == net)
    }

    fn finish(
        mut self,
        reader: &Reader<'_>,
        in_use: &BTreeSet<String>,
    ) -> (Vec<Net>, Notes, HashMap<String, usize>) {
        let mut found: HashMap<usize, Net> = HashMap::new();
        for pin in in_use {
            let Some(net) = self.set_of(pin) else {
                continue;
            };
            let net = found.entry(net).or_insert_with(Net::empty);
            if is_source(pin) {
                &mut net.sources
            } else {
                &mut net.destinations
            }
            .push(pin.clone());
        }
        for &pin in reader
            .decoded
            .driven
            .iter()
            .filter(|pin| !is_line(pin) && !in_use.contains(**pin))
        {
            let Some(net) = self.set_of(pin) else {
                continue;
            };
            found
                .entry(net)
                .or_insert_with(Net::empty)
                .tied
                .push(pin.to_owned());
        }
        // An output not in use may be joined to something all the same.
        for &pin in reader
            .drives
            .iter()
            .filter(|pin| is_source(pin) && !in_use.contains(**pin))
        {
            let Some(net) = self.set_of(pin) else {
                continue;
            };
            found
                .entry(net)
                .or_insert_with(Net::empty)
                .sources
                .push(pin.to_owned());
        }
        for entry in &reader.decoded.connections {
            let (Record::Wire {
                from: node, name, ..
            }
            | Record::Pass {
                first: node, name, ..
            }) = &entry.record
            else {
                continue;
            };
            let Some(net) = self.set_of(node) else {
                continue;
            };
            found
                .entry(net)
                .or_insert_with(Net::empty)
                .connections
                .push(name.clone());
        }
        let mut nets = Vec::new();
        let mut notes = Notes {
            unrouted: Vec::new(),
            unloaded: Vec::new(),
            undriven: Vec::new(),
        };
        for mut net in found.into_values() {
            net.sources.sort_by_cached_key(|pin| source_order(pin));
            for names in [&mut net.destinations, &mut net.tied, &mut net.connections] {
                names.sort_by_cached_key(|name| natural(name));
            }
            match (net.sources.first(), net.destinations.is_empty()) {
                (Some(name), false) => {
                    net.name.clone_from(name);
                    nets.push(net);
                }
                (Some(_), true) => {
                    let (tied, connections) = (&net.tied, &net.connections);
                    let unloaded = net.sources.into_iter().map(|pin| Unloaded {
                        pin,
                        tied: tied.clone(),
                        connections: connections.clone(),
                    });
                    notes.unloaded.extend(unloaded);
                }
                (None, _) => {
                    let unrouted = net
                        .destinations
                        .iter()
                        .map(|pin| PinNote { pin: pin.clone() });
                    notes.unrouted.extend(unrouted);
                    if !net.connections.is_empty() {
                        let pins = [net.destinations, net.tied].concat();
                        notes.undriven.push(Undriven {
                            pins,
                            connections: net.connections,
                        });
                    }
                }
            }
        }
        notes
            .undriven
            .sort_by_cached_key(|note| natural(&note.connections[0]));
        nets.sort_by_cached_key(|net| natural(&net.name));
        notes.unrouted.sort_by_cached_key(|note| natural(&note.pin));
        notes.unloaded.sort_by_cached_key(|note| natural(&note.pin));
        let mut net_of = HashMap::new();
        for (id, net) in nets.iter_mut().enumerate() {
            net.id = id;
            net_of.extend(
                net.sources
                    .iter()
                    .chain(&net.destinations)
                    .map(|pin| (pin.clone(), id)),
            );
        }
        (nets, notes, net_of)
    }
}
