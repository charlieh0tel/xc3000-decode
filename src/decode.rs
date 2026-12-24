//! From bits to the records of the part's table, and the account of every
//! bit.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::bitstream::Bitstream;
use crate::table::{BitKind, Entry, Record, Table};

/// The most of a group's records looked at together for a set of bits
/// that no one of them has.
const MOST_TOGETHER: usize = 4;

/// Bits that are on for no reason the table gives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unexplained {
    /// The bits, each `frame.position`.
    pub bits: Vec<String>,
    /// What the bits are among those of: the connections and options that
    /// share them, or what `XACT` says such a bit is.
    pub near: Vec<String>,
}

/// How many of the frames' bits are each kind, and how many of each are
/// on, that is, not as in the blank bitstream.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Account {
    /// All the frames' bits.
    pub total: usize,
    /// Those a connection or an option owns.
    pub configuration: usize,
    /// Start and stop bits.
    pub framing: usize,
    /// Those a readback puts a state in, which a bitstream leaves alone.
    pub readback: usize,
    /// Those `MakeBits` says configure nothing.
    pub unused: usize,
    /// None of these.
    pub unknown: usize,
    /// Configuration bits that are on.
    pub on: usize,
    /// Bits that are on that nothing explains.
    pub unexplained: usize,
}

/// The records that are on, and what is left over.
#[derive(Debug)]
pub(crate) struct Decoded<'table> {
    /// Each option that is not at its default, and each that is.
    settings: HashMap<&'table str, &'table str>,
    /// The options that are not at their default.
    changed: HashSet<&'table str>,
    /// The connections that are on.
    pub(crate) connections: Vec<&'table Entry>,
    /// The pins and clock lines with a connection on.
    pub(crate) driven: HashSet<&'table str>,
    pub(crate) unexplained: Vec<Unexplained>,
    pub(crate) account: Account,
}

impl<'table> Decoded<'table> {
    pub(crate) fn new(table: &'table Table, bitstream: &Bitstream) -> Self {
        let is_on = |bit: usize| bitstream.bit(bit) != table.blank[bit];
        let show = |bit: usize| {
            format!(
                "{}.{}",
                bit / bitstream.format().frame_bits,
                bit % bitstream.format().frame_bits
            )
        };
        let mut decoded = Self {
            settings: HashMap::new(),
            changed: HashSet::new(),
            connections: Vec::new(),
            driven: HashSet::new(),
            unexplained: Vec::new(),
            account: account(table, &is_on),
        };
        for group in &table.groups {
            let on: HashSet<usize> = group
                .bits
                .iter()
                .copied()
                .filter(|&bit| is_on(bit))
                .collect();
            if on.is_empty() {
                continue;
            }
            let (found, left) = explain(table, &group.entries, &on);
            for index in found {
                decoded.add(&table.entries[index]);
            }
            if !left.is_empty() {
                let mut near: Vec<String> = group
                    .entries
                    .iter()
                    .map(|&index| &table.entries[index])
                    .filter(|entry| entry.bits.iter().any(|bit| left.contains(bit)))
                    .map(|entry| entry.record.to_string())
                    .collect();
                near.sort_unstable();
                decoded.unexplained.push(Unexplained {
                    bits: left.into_iter().map(show).collect(),
                    near,
                });
            }
        }
        for (bit, kind) in table.kinds.iter().enumerate() {
            let near = match kind {
                BitKind::Configuration | BitKind::Framing => continue,
                BitKind::Readback => "a readback bit",
                BitKind::Unused => "a bit that configures nothing",
                BitKind::Unknown => "no known use",
            };
            if is_on(bit) {
                decoded.unexplained.push(Unexplained {
                    bits: vec![show(bit)],
                    near: vec![near.to_owned()],
                });
            }
        }
        decoded.account.unexplained = decoded
            .unexplained
            .iter()
            .map(|found| found.bits.len())
            .sum();
        for (chooser, &index) in &table.defaults {
            if let Record::Set { element, value } = &table.entries[index].record
                && !decoded.changed.contains(chooser.as_str())
            {
                decoded.settings.insert(element, value);
            }
        }
        decoded
    }

    fn add(&mut self, entry: &'table Entry) {
        match &entry.record {
            Record::Set { element, value } => {
                self.settings.insert(element, value);
                self.changed.insert(element);
            }
            Record::Wire { to, .. } => {
                self.driven.insert(to);
                self.connections.push(entry);
            }
            Record::Pass { .. } => self.connections.push(entry),
        }
    }

    /// An option's value: `None` when it has no default and none is set.
    pub(crate) fn setting(&self, element: &str) -> Option<&'table str> {
        self.settings.get(element).copied()
    }

    /// The blocks with an option not at its default.
    pub(crate) fn changed_blocks(&self) -> HashSet<&'table str> {
        self.changed
            .iter()
            .filter_map(|element| element.split_once('.').map(|(block, _)| block))
            .collect()
    }

    /// Whether an option that is on or not is on.
    pub(crate) fn is_set(&self, element: &str) -> bool {
        self.changed.contains(element)
    }
}

fn account(table: &Table, is_on: &impl Fn(usize) -> bool) -> Account {
    let mut account = Account {
        total: table.kinds.len(),
        ..Account::default()
    };
    for (bit, kind) in table.kinds.iter().enumerate() {
        match kind {
            BitKind::Configuration => {
                account.configuration += 1;
                account.on += usize::from(is_on(bit));
            }
            BitKind::Framing => account.framing += 1,
            BitKind::Readback => account.readback += 1,
            BitKind::Unused => account.unused += 1,
            BitKind::Unknown => account.unknown += 1,
        }
    }
    account
}

/// The fewest records whose bits together are exactly those on, at most
/// one of them for each thing chosen; or, if none are, no record and all
/// the bits.
fn explain(table: &Table, entries: &[usize], on: &HashSet<usize>) -> (Vec<usize>, Vec<usize>) {
    let fits: Vec<usize> = entries
        .iter()
        .copied()
        .filter(|&index| table.entries[index].bits.iter().all(|bit| on.contains(bit)))
        .collect();
    // Records that share no bit with another that fits stand alone.
    let alone = |index: usize| {
        let bits = &table.entries[index].bits;
        fits.iter().all(|&other| {
            other == index
                || !table.entries[other]
                    .bits
                    .iter()
                    .any(|bit| bits.contains(bit))
        })
    };
    let (certain, contested): (Vec<usize>, Vec<usize>) =
        fits.iter().partition(|&&index| alone(index));
    let explained = |chosen: &[usize]| -> HashSet<usize> {
        chosen
            .iter()
            .flat_map(|&index| table.entries[index].bits.iter().copied())
            .collect()
    };
    let rest: HashSet<usize> = on.difference(&explained(&certain)).copied().collect();
    for count in 0..=MOST_TOGETHER.min(contested.len()) {
        let mut fits = |chosen: &[usize]| {
            let mut choosers = HashSet::new();
            explained(chosen) == rest
                && chosen
                    .iter()
                    .filter_map(|&index| table.entries[index].record.exclusive())
                    .all(|chooser| choosers.insert(chooser))
        };
        if let Some(chosen) = combination(&contested, count, &mut fits) {
            return ([certain, chosen].concat(), Vec::new());
        }
    }
    let mut left: Vec<usize> = rest.into_iter().collect();
    left.sort_unstable();
    (certain, left)
}

/// The first `count` of `from`, in order, that `accept` takes.
fn combination(
    from: &[usize],
    count: usize,
    accept: &mut impl FnMut(&[usize]) -> bool,
) -> Option<Vec<usize>> {
    fn extend(
        from: &[usize],
        count: usize,
        chosen: &mut Vec<usize>,
        accept: &mut impl FnMut(&[usize]) -> bool,
    ) -> bool {
        if count == 0 {
            return accept(chosen);
        }
        for (place, &index) in from.iter().enumerate() {
            chosen.push(index);
            if extend(&from[place + 1..], count - 1, chosen, accept) {
                return true;
            }
            chosen.pop();
        }
        false
    }
    let mut chosen = Vec::new();
    extend(from, count, &mut chosen, accept).then_some(chosen)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::Decoded;
    use crate::bitstream::Bitstream;
    use crate::part::Part;
    use crate::table::{BitKind, Record, Table};

    /// The blank bitstream but for some bits.
    fn with_on(table: &Table, part: Part, on: &[usize]) -> Bitstream {
        let bits = table
            .blank
            .iter()
            .enumerate()
            .map(|(bit, &blank)| blank != on.contains(&bit));
        Bitstream::of_data(bits.collect(), part.format())
    }

    /// Every record alone in the blank bitstream is what is decoded, and
    /// nothing else is.
    #[test]
    fn every_record_decodes_to_itself() {
        for part in [Part::Xc3042, Part::Xc3042A] {
            let table = Table::of(part).expect("the table");
            for (index, entry) in table
                .entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| !entry.bits.is_empty())
            {
                let decoded = Decoded::new(table, &with_on(table, part, &entry.bits));
                assert_eq!(decoded.unexplained, [], "{part} {}", entry.record);
                assert_eq!(decoded.account.on, entry.bits.len());
                match &entry.record {
                    Record::Set { element, value } => {
                        assert_eq!(decoded.setting(element), Some(value.as_str()), "{part}");
                        assert!(decoded.connections.is_empty(), "{part} {}", entry.record);
                    }
                    Record::Wire { .. } | Record::Pass { .. } => {
                        assert_eq!(decoded.connections.len(), 1, "{part} {}", entry.record);
                        assert!(std::ptr::eq(
                            decoded.connections[0],
                            &raw const table.entries[index]
                        ));
                    }
                }
            }
        }
    }

    /// The frames' bits are all of a kind, but for ten that `MakeBits`'s
    /// mask has as configuration and no design has been seen to change.
    #[test]
    fn every_bit_is_accounted_for() {
        const UNKNOWN: usize = 10;
        for part in [Part::Xc3042, Part::Xc3042A] {
            let table = Table::of(part).expect("the table");
            let count = |kind: BitKind| table.kinds.iter().filter(|&&found| found == kind).count();
            assert_eq!(table.kinds.len(), 285 * 108);
            assert_eq!(count(BitKind::Framing), 285 * 4);
            assert_eq!(count(BitKind::Readback), 2 * (12 * 12 + 96));
            assert_eq!(count(BitKind::Unknown), UNKNOWN, "{part}");
            let owned: HashSet<usize> = table
                .entries
                .iter()
                .flat_map(|entry| entry.bits.iter().copied())
                .collect();
            assert_eq!(count(BitKind::Configuration), owned.len(), "{part}");
        }
    }

    /// A bit no record owns, and part of a record's bits, are reported.
    #[test]
    fn what_no_record_explains_is_reported() {
        let part = Part::Xc3042;
        let table = Table::of(part).expect("the table");
        for kind in [BitKind::Readback, BitKind::Unused, BitKind::Unknown] {
            let bit = table
                .kinds
                .iter()
                .position(|&found| found == kind)
                .expect("such a bit");
            let decoded = Decoded::new(table, &with_on(table, part, &[bit]));
            assert_eq!(decoded.unexplained.len(), 1, "{kind:?}");
            assert_eq!(decoded.account.unexplained, 1, "{kind:?}");
        }
        let alone = |bit: usize| table.entries.iter().any(|entry| entry.bits == [bit]);
        let half = table
            .entries
            .iter()
            .find(|entry| entry.bits.len() == 2 && !entry.bits.iter().any(|&bit| alone(bit)))
            .expect("a record of two bits neither of which is one's alone");
        let decoded = Decoded::new(table, &with_on(table, part, &half.bits[..1]));
        assert_eq!(decoded.account.unexplained, 1);
        assert!(
            decoded.unexplained[0]
                .near
                .contains(&half.record.to_string())
        );
    }
}
