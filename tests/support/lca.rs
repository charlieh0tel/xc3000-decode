//! Reading XACT's design files, as far as the tests need: each block's
//! configuration and each net's pins.

use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A block: its base, its `Config` record by tag, and its functions.
#[derive(Debug, Default, Clone)]
pub(crate) struct Block {
    pub(crate) base: String,
    pub(crate) config: HashMap<String, Vec<String>>,
    pub(crate) functions: BTreeMap<String, Expression>,
}

impl Block {
    /// A tag's options.
    pub(crate) fn options(&self, tag: &str) -> &[String] {
        self.config.get(tag).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn has(&self, tag: &str, option: &str) -> bool {
        self.options(tag).iter().any(|given| given == option)
    }
}

/// A design as routed.
#[derive(Debug, Default)]
pub(crate) struct Lca {
    /// The part and package as XACT writes them: `3042APC84`.
    pub(crate) part: String,
    pub(crate) blocks: BTreeMap<String, Block>,
    pub(crate) nets: BTreeMap<String, BTreeSet<String>>,
}

impl Lca {
    pub(crate) fn parse(text: &str) -> Self {
        let mut lca = Self::default();
        let mut block: Option<String> = None;
        for line in text.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            match (words.as_slice(), &block) {
                (["Design", part, ..], _) => lca.part = (*part).to_owned(),
                (["Editblk", name], _) => {
                    block = Some(name.to_uppercase());
                    lca.blocks.entry(name.to_uppercase()).or_default();
                }
                (["Endblk"], _) => block = None,
                (["Base", base], Some(name)) => {
                    lca.blocks.get_mut(name).expect("an open block").base = (*base).to_owned();
                }
                (["Config", tags @ ..], Some(name)) => {
                    let config = &mut lca.blocks.get_mut(name).expect("an open block").config;
                    for tag in tags {
                        let mut parts = tag.split(':').map(str::to_owned);
                        let name = parts.next().expect("a tag");
                        config.insert(name, parts.filter(|part| !part.is_empty()).collect());
                    }
                }
                (["Equate", function, "=", ..], Some(name)) => {
                    let (_, expression) = line.split_once('=').expect("an equation");
                    let functions = &mut lca.blocks.get_mut(name).expect("an open block").functions;
                    functions.insert((*function).to_owned(), Expression::parse(expression));
                }
                (["Addnet" | "Addpin", net, pins @ ..], _) => {
                    let pins = pins.iter().map(|pin| pin.to_uppercase());
                    lca.nets.entry((*net).to_owned()).or_default().extend(pins);
                }
                _ => {}
            }
        }
        lca
    }
}

/// A Boolean expression: `~` not, `@` exclusive or, `*` and, `+` or, the
/// tightest first.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Expression {
    Constant(bool),
    Input(String),
    Not(Box<Expression>),
    Xor(Box<Expression>, Box<Expression>),
    And(Box<Expression>, Box<Expression>),
    Or(Box<Expression>, Box<Expression>),
}

type Combine = fn(Box<Expression>, Box<Expression>) -> Expression;
/// The operators of two sides, the loosest first.
const OPERATORS: [(char, Combine); 3] = [
    ('+', Expression::Or),
    ('*', Expression::And),
    ('@', Expression::Xor),
];

impl Expression {
    pub(crate) fn parse(text: &str) -> Self {
        let characters: Vec<char> = text
            .chars()
            .filter(|character| !character.is_whitespace())
            .collect();
        let mut at = 0;
        let expression = Self::binary(&characters, &mut at, &OPERATORS);
        assert_eq!(at, characters.len(), "trailing characters in {text:?}");
        expression
    }

    fn binary(text: &[char], at: &mut usize, operators: &[(char, Combine)]) -> Self {
        let Some((&(operator, combine), tighter)) = operators.split_first() else {
            return Self::unary(text, at);
        };
        let mut expression = Self::binary(text, at, tighter);
        while text.get(*at) == Some(&operator) {
            *at += 1;
            expression = combine(
                Box::new(expression),
                Box::new(Self::binary(text, at, tighter)),
            );
        }
        expression
    }

    fn unary(text: &[char], at: &mut usize) -> Self {
        let first = text[*at];
        *at += 1;
        match first {
            '~' => Self::Not(Box::new(Self::unary(text, at))),
            '(' => {
                let expression = Self::binary(text, at, &OPERATORS);
                assert_eq!(text.get(*at), Some(&')'), "a parenthesis not closed");
                *at += 1;
                expression
            }
            '0' | '1' => Self::Constant(first == '1'),
            _ => {
                let start = *at - 1;
                while text.get(*at).is_some_and(char::is_ascii_alphanumeric) {
                    *at += 1;
                }
                Self::Input(text[start..*at].iter().collect())
            }
        }
    }

    pub(crate) fn inputs(&self, found: &mut BTreeSet<String>) {
        match self {
            Self::Constant(_) => {}
            Self::Input(name) => {
                found.insert(name.clone());
            }
            Self::Not(side) => side.inputs(found),
            Self::Xor(left, right) | Self::And(left, right) | Self::Or(left, right) => {
                left.inputs(found);
                right.inputs(found);
            }
        }
    }

    pub(crate) fn value(&self, on: &BTreeSet<&str>) -> bool {
        match self {
            Self::Constant(value) => *value,
            Self::Input(name) => on.contains(name.as_str()),
            Self::Not(side) => !side.value(on),
            Self::Xor(left, right) => left.value(on) != right.value(on),
            Self::And(left, right) => left.value(on) && right.value(on),
            Self::Or(left, right) => left.value(on) || right.value(on),
        }
    }

    /// Whether two expressions agree for every value of their inputs.
    pub(crate) fn same_as(&self, other: &Self) -> bool {
        let mut inputs = BTreeSet::new();
        self.inputs(&mut inputs);
        other.inputs(&mut inputs);
        let inputs: Vec<&str> = inputs.iter().map(String::as_str).collect();
        (0..1_usize << inputs.len()).all(|values| {
            let on = inputs
                .iter()
                .enumerate()
                .filter(|&(place, _)| values >> place & 1 == 1)
                .map(|(_, &name)| name);
            let on: BTreeSet<&str> = on.collect();
            self.value(&on) == other.value(&on)
        })
    }
}
