//! Reading a part's table: `derive/make_tables.py` says what each record
//! is.

use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

use thiserror::Error;

use crate::part::{Format, Part};

/// How the node between a clock line's multiplexer and the line is named.
const CLOCK_MULTIPLEXER: &str = "mux.";

/// A table that does not read as its script writes it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{part}'s table, line {line}: {problem}")]
pub struct TableError {
    part: String,
    line: usize,
    problem: &'static str,
}

/// What a record says when its bits are on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Record {
    /// A connection one way, by the nodes it joins.
    Wire {
        from: String,
        to: String,
        name: String,
    },
    /// A connection that carries either way.
    Pass {
        first: String,
        second: String,
        name: String,
    },
    /// An option of a block or of the part.
    Set { element: String, value: String },
}

impl fmt::Display for Record {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wire { name, .. } | Self::Pass { name, .. } => formatter.write_str(name),
            Self::Set { element, value } => write!(formatter, "{element}={value}"),
        }
    }
}

impl Record {
    /// What the record is a choice for, where only one can be made.
    pub(crate) fn chooser(&self) -> Option<&str> {
        match self {
            Self::Wire { to, .. } => Some(to),
            Self::Set { element, .. } => Some(element),
            Self::Pass { .. } => None,
        }
    }

    /// What only one record can be on for: a pin or an option, but not a
    /// line, which any number of outputs may drive.
    pub(crate) fn exclusive(&self) -> Option<&str> {
        self.chooser().filter(|chooser| !is_line(chooser))
    }
}

/// Whether a node is a line and not a block's pin.
pub(crate) fn is_line(node: &str) -> bool {
    ["row.", "col.", CLOCK_MULTIPLEXER]
        .iter()
        .any(|line| node.starts_with(line))
}

/// A record and the bits that are on when it is.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub(crate) record: Record,
    pub(crate) bits: Vec<usize>,
}

/// Records whose bits are read together, as they share some.
#[derive(Debug, Clone, Default)]
pub(crate) struct Group {
    /// Indexes of [`Table::entries`].
    pub(crate) entries: Vec<usize>,
    pub(crate) bits: Vec<usize>,
}

/// What a bit of the frames is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BitKind {
    /// Some record's.
    Configuration,
    /// A frame's start or stop bit.
    Framing,
    /// Where a readback puts a flip-flop's or a pad's state.
    Readback,
    /// `MakeBits` says it configures nothing.
    Unused,
    /// None of these.
    Unknown,
}

#[derive(Debug, Clone)]
pub(crate) struct Table {
    pub(crate) entries: Vec<Entry>,
    pub(crate) groups: Vec<Group>,
    /// What each element or node is when none of its records' bits are on.
    pub(crate) defaults: HashMap<String, usize>,
    /// Connections that are always there, from node to node.
    pub(crate) fixed: Vec<(String, String)>,
    /// The pad of each clock buffer's dedicated input.
    pub(crate) dedicated: HashMap<String, String>,
    /// Each pad's package pins, in the order of the pads.
    pub(crate) pads: Vec<(String, Vec<Option<String>>)>,
    /// Whether each bit is a one in the blank bitstream.
    pub(crate) blank: Vec<bool>,
    pub(crate) kinds: Vec<BitKind>,
}

impl Table {
    /// A part's table, read once.
    pub(crate) fn of(part: Part) -> Result<&'static Self, TableError> {
        static XC3042: OnceLock<Result<Table, TableError>> = OnceLock::new();
        static XC3042A: OnceLock<Result<Table, TableError>> = OnceLock::new();
        let table = match part {
            Part::Xc3042 => &XC3042,
            Part::Xc3042A => &XC3042A,
        };
        table
            .get_or_init(|| Self::load(part))
            .as_ref()
            .map_err(Clone::clone)
    }

    fn load(part: Part) -> Result<Self, TableError> {
        let format = part.format();
        let mut table = Self {
            entries: Vec::new(),
            groups: Vec::new(),
            defaults: HashMap::new(),
            fixed: Vec::new(),
            dedicated: HashMap::new(),
            pads: Vec::new(),
            blank: (0..format.data_bits())
                .map(|bit| bit % format.frame_bits != 0)
                .collect(),
            kinds: (0..format.data_bits())
                .map(
                    |bit| match crate::bitstream::is_framing(bit % format.frame_bits, format) {
                        true => BitKind::Framing,
                        false => BitKind::Unknown,
                    },
                )
                .collect(),
        };
        for (index, line) in part.table().lines().enumerate() {
            table.read(line, format).map_err(|problem| TableError {
                part: part.to_string(),
                line: index + 1,
                problem,
            })?;
        }
        table.group();
        Ok(table)
    }

    fn read(&mut self, line: &str, format: Format) -> Result<(), &'static str> {
        let words: Vec<&str> = line.split(' ').collect();
        let text = |word: &str| word.to_owned();
        match words[..] {
            ["#", ..] => {}
            ["wire", from, to, name, ref bits @ ..] => {
                self.push(
                    Record::Wire {
                        from: text(from),
                        to: text(to),
                        name: text(name),
                    },
                    bits,
                    format,
                )?;
            }
            ["pass", first, second, name, ref bits @ ..] => {
                let record = Record::Pass {
                    first: text(first),
                    second: text(second),
                    name: text(name),
                };
                self.push(record, bits, format)?;
            }
            ["set", element, value, ref bits @ ..] => {
                self.push(
                    Record::Set {
                        element: text(element),
                        value: text(value),
                    },
                    bits,
                    format,
                )?;
            }
            ["fixed", from, to, _name] => self.fixed.push((text(from), text(to))),
            ["dedicated", buffer, pad] => {
                self.dedicated.insert(text(buffer), text(pad));
            }
            ["pad", pad, ref pins @ ..] => {
                self.pads.push((
                    text(pad),
                    pins.iter()
                        .map(|&pin| (pin != "-").then(|| text(pin)))
                        .collect(),
                ));
            }
            ["zero", ref bits @ ..] => {
                for bit in parse_bits(bits, format)? {
                    self.blank[bit] = false;
                }
            }
            ["state", _, _, ref bits @ ..] => self.mark(bits, BitKind::Readback, format)?,
            ["unused", ref bits @ ..] => self.mark(bits, BitKind::Unused, format)?,
            _ => return Err("no such record"),
        }
        Ok(())
    }

    fn mark(&mut self, bits: &[&str], kind: BitKind, format: Format) -> Result<(), &'static str> {
        for bit in parse_bits(bits, format)? {
            self.kinds[bit] = kind;
        }
        Ok(())
    }

    fn push(&mut self, record: Record, bits: &[&str], format: Format) -> Result<(), &'static str> {
        let bits = if bits == ["-"] {
            Vec::new()
        } else {
            parse_bits(bits, format)?
        };
        for &bit in &bits {
            self.kinds[bit] = BitKind::Configuration;
        }
        if bits.is_empty() {
            let chooser = record
                .chooser()
                .ok_or("a connection either way with no bits")?;
            if self
                .defaults
                .insert(chooser.to_owned(), self.entries.len())
                .is_some()
            {
                return Err("a second default");
            }
        }
        self.entries.push(Entry { record, bits });
        Ok(())
    }

    /// Puts the entries that share bits, or choose for the same thing, in
    /// one group.
    fn group(&mut self) {
        let mut sets = Sets::new(self.entries.len());
        let mut owners: HashMap<usize, usize> = HashMap::new();
        let mut choosers: HashMap<&str, usize> = HashMap::new();
        for (index, entry) in self.entries.iter().enumerate() {
            for &bit in &entry.bits {
                sets.join(index, *owners.entry(bit).or_insert(index));
            }
            if let Some(chooser) = entry.record.exclusive().filter(|_| !entry.bits.is_empty()) {
                sets.join(index, *choosers.entry(chooser).or_insert(index));
            }
        }
        let mut places: HashMap<usize, usize> = HashMap::new();
        for (index, entry) in self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| !entry.bits.is_empty())
        {
            let place = *places.entry(sets.find(index)).or_insert_with(|| {
                self.groups.push(Group::default());
                self.groups.len() - 1
            });
            let group = &mut self.groups[place];
            group.entries.push(index);
            for &bit in &entry.bits {
                if !group.bits.contains(&bit) {
                    group.bits.push(bit);
                }
            }
        }
    }
}

/// Bits written `frame.position`, as places in the frames end to end.
fn parse_bits(words: &[&str], format: Format) -> Result<Vec<usize>, &'static str> {
    let parse = |word: &&str| {
        let (frame, position) = word.split_once('.')?;
        let (frame, position): (usize, usize) = (frame.parse().ok()?, position.parse().ok()?);
        (frame < format.frames && position < format.frame_bits)
            .then_some(frame * format.frame_bits + position)
    };
    if words.is_empty() {
        return Err("no bits");
    }
    words
        .iter()
        .map(parse)
        .collect::<Option<_>>()
        .ok_or("not a bit of the frames")
}

/// Disjoint sets of small numbers.
#[derive(Debug, Clone)]
pub(crate) struct Sets {
    parents: Vec<usize>,
}

impl Sets {
    pub(crate) fn new(count: usize) -> Self {
        Self {
            parents: (0..count).collect(),
        }
    }

    pub(crate) fn find(&mut self, member: usize) -> usize {
        let mut root = member;
        while self.parents[root] != root {
            self.parents[root] = self.parents[self.parents[root]];
            root = self.parents[root];
        }
        root
    }

    pub(crate) fn join(&mut self, first: usize, second: usize) {
        let (first, second) = (self.find(first), self.find(second));
        self.parents[first] = second;
    }
}
