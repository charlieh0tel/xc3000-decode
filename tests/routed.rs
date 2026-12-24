//! Every design in `tests/designs`, decoded from the bitstream XACT built
//! and compared with the design XACT built it from.

#[path = "support/lca.rs"]
mod lca;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use lca::{Block, Expression, Lca};
use xc3000_decode::design::Design;
use xc3000_decode::io_block::{IoBlock, Storage};
use xc3000_decode::logic_block::{LogicBlock, Mode};
use xc3000_decode::part::{Package, Part};

/// The designs `derive/build_designs.py` and `derive/build_written.py`
/// build.
const DESIGNS: usize = 21;

/// The bitstreams in a directory.
fn designs(directory: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(directory)
        .expect("the designs")
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "bit"))
        .collect();
    found.sort();
    found
}

/// The part and package an LCA names.
fn target(lca: &Lca) -> (Part, Package) {
    match lca.part.as_str() {
        "3042PC84" => (Part::Xc3042, Package::Pc84),
        "3042PQ100" => (Part::Xc3042, Package::Pq100),
        "3042APC84" => (Part::Xc3042A, Package::Pc84),
        "3042APQ100" => (Part::Xc3042A, Package::Pq100),
        other => panic!("no such part: {other}"),
    }
}

/// What differs, a line each.
struct Problems(Vec<String>);

impl Problems {
    fn check<T: PartialEq + std::fmt::Debug>(&mut self, what: &str, want: T, got: T) {
        if want != got {
            self.0
                .push(format!("{what}: XACT {want:?}, decoded {got:?}"));
        }
    }
}

/// A block's one function in mode F or FGM: E chooses between F and G.
fn merged(f: Expression, g: Expression) -> Expression {
    let select = || Box::new(Expression::Input("E".to_owned()));
    let low = Expression::And(Box::new(Expression::Not(select())), Box::new(f));
    let high = Expression::And(select(), Box::new(g));
    Expression::Or(Box::new(low), Box::new(high))
}

/// A mode's functions, the two of mode FGM as the one they make.
fn functions(
    is_merged: bool,
    f: Option<Expression>,
    g: Option<Expression>,
) -> [Option<Expression>; 2] {
    match (f, g) {
        (Some(f), Some(g)) if is_merged => [Some(merged(f, g)), None],
        (f, g) => [f, g],
    }
}

fn check_logic_block(problems: &mut Problems, tile: &str, block: &Block, decoded: &LogicBlock) {
    // In mode FGM with the same inputs to F and G the bitstream is mode
    // F's.
    let inputs = |tag: &str| block.options(tag).iter().collect::<BTreeSet<_>>();
    let is_one = block.base == "FGM" && inputs("F") == inputs("G");
    let mode = match decoded.mode {
        Mode::Two => "FG",
        Mode::One => "F",
        Mode::Merged => "FGM",
    };
    problems.check(
        &format!("{tile} base"),
        if is_one { "F" } else { &block.base },
        mode,
    );
    let parse = |equation: &Option<String>| equation.as_deref().map(Expression::parse);
    let equations = &decoded.equations;
    let got = functions(
        decoded.mode == Mode::Merged,
        parse(&equations.f),
        parse(&equations.g),
    );
    let given = |name: &str| block.functions.get(name).cloned();
    let want = functions(block.base == "FGM", given("F"), given("G"));
    for (want, got) in want.into_iter().zip(got) {
        if let Some(want) = want
            && !got.as_ref().is_some_and(|got| got.same_as(&want))
        {
            problems
                .0
                .push(format!("{tile}: XACT {want:?}, decoded {got:?}"));
        }
    }
    let first = |tag: &str| match block.options(tag).first().map(String::as_str) {
        Some("M") if is_one => Some("F"),
        option => option,
    };
    for (tag, data, output, source, is_used) in [
        (
            "X",
            "DX",
            &decoded.outputs.x,
            &decoded.data.x,
            decoded.flip_flops.x,
        ),
        (
            "Y",
            "DY",
            &decoded.outputs.y,
            &decoded.data.y,
            decoded.flip_flops.y,
        ),
    ] {
        if let Some(want) = first(tag) {
            problems.check(&format!("{tile} {tag}"), want, output.as_str());
        }
        if let Some(want) = first(data).filter(|_| is_used) {
            problems.check(&format!("{tile} {data}"), want, source.as_str());
        }
    }
    problems.check(
        &format!("{tile} EC"),
        block.has("ENCLK", "EC"),
        decoded.enable_clock,
    );
    problems.check(
        &format!("{tile} RD"),
        block.has("RSTDIR", "RD"),
        decoded.direct_reset,
    );
    problems.check(
        &format!("{tile} K inverted"),
        block.has("CLK", "NOT"),
        decoded.clock_invert,
    );
}

fn check_io_block(
    problems: &mut Problems,
    pad: &str,
    block: &Block,
    decoded: &IoBlock,
    pins: &BTreeSet<String>,
) {
    let mut check =
        |what: &str, want: bool, got: bool| problems.check(&format!("{pad} {what}"), want, got);
    let (is_input, is_output) = (
        !block.options("IN").is_empty(),
        !block.options("OUT").is_empty(),
    );
    // A direct input is a connection, not a setting.
    if pins.contains(&format!("{pad}.I")) {
        check("direct input", block.has("IN", "I"), decoded.input.direct);
    }
    let registered = block.has("IN", "IQ");
    check("registered input", registered, decoded.input.registered);
    // MakeBits pulls up a pad nothing uses (DSREF2, 7-18).
    check(
        "pull-up",
        block.has("IN", "PULLUP") || !(is_input || is_output),
        decoded.pullup,
    );
    if registered {
        let latch = block.has("IN", "LATCH");
        check("latch", latch, decoded.input.storage == Storage::Latch);
        // XACT names a latch's sense the other way about (DSREF3, 4-70).
        check(
            "input clock inverted",
            block.has("IN", "IKNOT") != latch,
            decoded.input.clock_invert == Some(true),
        );
    }
    check("output", is_output, decoded.output.enabled);
    if is_output {
        check(
            "registered output",
            block.has("OUT", "OQ"),
            decoded.output.registered,
        );
        check(
            "inverted output",
            block.has("OUT", "NOT"),
            decoded.output.invert,
        );
        check("fast output", block.has("OUT", "FAST"), decoded.output.fast);
        check("3-state", block.has("TRI", "T"), decoded.output.three_state);
        check(
            "3-state inverted",
            block.has("TRI", "NOT"),
            decoded.output.three_state_invert,
        );
    }
    if block.has("OUT", "OQ") {
        check(
            "output clock inverted",
            block.has("OUT", "OKNOT"),
            decoded.output.clock_invert == Some(true),
        );
    }
}

/// The function inputs a net joins to a logic block that has no use for
/// them.  On its multiplexer's default input such a pin looks the same
/// connected or not, so a decode cannot have it.
fn idle_inputs(lca: &Lca) -> BTreeSet<String> {
    let mut idle = BTreeSet::new();
    for (tile, block) in lca.blocks.iter().filter(|(_, block)| block.base != "IO") {
        let is_used = |input: &str| {
            block.has("F", input) || block.has("G", input) || (input == "E" && block.base == "FGM")
        };
        idle.extend(
            ["A", "B", "C", "D", "E"]
                .iter()
                .filter(|input| !is_used(input))
                .map(|input| format!("{tile}.{input}")),
        );
    }
    idle
}

/// Whether a pad is used by its dedicated clock input alone, which a design
/// may leave without a block.
fn is_clock_alone(block: &IoBlock) -> bool {
    block.dedicated_clock.is_some() && block.pins.is_empty() && block.pullup
}

fn check(lca: &Lca, design: &Design) -> Vec<String> {
    let mut problems = Problems(Vec::new());
    for found in &design.unexplained {
        problems.0.push(format!("unexplained: {found:?}"));
    }
    let pads: BTreeMap<&str, &str> = design
        .pad_pins
        .iter()
        .map(|(pad, pin)| (pin.as_str(), pad.as_str()))
        .collect();
    let pad_of = |name: &str| pads.get(name).copied().unwrap_or(name).to_owned();
    let pin_of = |pin: &String| match pin.rsplit_once('.') {
        Some((block, name)) => format!("{}.{name}", pad_of(block)),
        None => pin.clone(),
    };
    let nets: BTreeMap<&str, BTreeSet<String>> = lca
        .nets
        .iter()
        .map(|(name, pins)| (name.as_str(), pins.iter().map(pin_of).collect()))
        .collect();
    let on_nets = design.nets.iter().flat_map(|net| {
        [&net.sources, &net.destinations, &net.tied]
            .into_iter()
            .flatten()
    });
    let decoded_pins: BTreeSet<&String> = on_nets
        .chain(design.unloaded.iter().flat_map(|output| &output.tied))
        .collect();
    let idle = idle_inputs(lca);
    let nets: BTreeMap<&str, BTreeSet<String>> = nets
        .into_iter()
        .map(|(name, pins)| {
            (
                name,
                pins.into_iter()
                    .filter(|pin| decoded_pins.contains(pin) || !idle.contains(pin))
                    .collect(),
            )
        })
        .collect();
    let all_pins: BTreeSet<String> = nets.values().flatten().cloned().collect();

    let mut blocks: BTreeSet<String> = BTreeSet::new();
    let iobs: BTreeMap<&str, &IoBlock> = design
        .iobs
        .iter()
        .map(|(pad, block)| (pad.as_str(), block))
        .collect();
    for (name, block) in &lca.blocks {
        let name = pad_of(name);
        if block.base == "IO" {
            match iobs.get(name.as_str()) {
                Some(decoded) => check_io_block(&mut problems, &name, block, decoded, &all_pins),
                // As MakeBits leaves a pad nothing uses.
                None if block.options("IN").iter().all(|option| option == "PULLUP")
                    && block.options("OUT").is_empty() => {}
                None => problems.0.push(format!("{name}: not decoded")),
            }
        } else {
            match design.clbs.get(&name) {
                Some(decoded) => check_logic_block(&mut problems, &name, block, decoded),
                None => problems.0.push(format!("{name}: not decoded")),
            }
        }
        blocks.insert(name);
    }
    let decoded_iobs = design
        .iobs
        .iter()
        .filter(|(_, block)| !is_clock_alone(block))
        .map(|(pad, _)| pad);
    for name in design
        .clbs
        .keys()
        .chain(decoded_iobs)
        .filter(|name| !blocks.contains(*name))
    {
        problems
            .0
            .push(format!("{name}: decoded, not in the design"));
    }

    let mut decoded: BTreeSet<BTreeSet<String>> = BTreeSet::new();
    for net in &design.nets {
        decoded.insert(
            [&net.sources, &net.destinations, &net.tied]
                .into_iter()
                .flatten()
                .cloned()
                .collect(),
        );
    }
    for output in design
        .unloaded
        .iter()
        .filter(|output| !output.tied.is_empty())
    {
        decoded.insert(output.tied.iter().chain([&output.pin]).cloned().collect());
    }
    let wanted: BTreeSet<BTreeSet<String>> = nets.values().cloned().collect();
    for (name, pins) in &nets {
        if !decoded.contains(pins) {
            let near = decoded
                .iter()
                .find(|found| found.intersection(pins).next().is_some());
            problems
                .0
                .push(format!("net {name}: {pins:?}, decoded {near:?}"));
        }
    }
    for pins in decoded.difference(&wanted) {
        problems.0.push(format!("a net in no design: {pins:?}"));
    }
    let alone = design
        .unloaded
        .iter()
        .filter(|output| output.tied.is_empty())
        .map(|output| &output.pin);
    for pin in design.unrouted.iter().map(|note| &note.pin).chain(alone) {
        problems.0.push(format!("{pin} is on no net"));
    }
    problems.0
}

/// Every disagreement among a directory's designs, and how many it has.
fn check_all(directory: &Path) -> (usize, Vec<String>) {
    let found = designs(directory);
    let mut failures = Vec::new();
    for path in &found {
        let lca = Lca::parse(&String::from_utf8_lossy(
            &fs::read(path.with_extension("lca")).expect("the routed design"),
        ));
        let (part, package) = target(&lca);
        let design = Design::decode(&fs::read(path).expect("the bitstream"), part, package)
            .expect("a sound bitstream");
        for problem in check(&lca, &design) {
            failures.push(format!(
                "{}: {problem}",
                path.file_stem().expect("a name").display()
            ));
        }
    }
    (found.len(), failures)
}

#[test]
fn every_design_decodes_to_what_xact_routed() {
    let (count, failures) = check_all(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs"));
    assert!(
        failures.is_empty(),
        "{} disagreements:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(count, DESIGNS);
}

/// Fewer pins than the tied design joins.
const LEAST_TIED: usize = 1000;

/// A design whose unused parts `MakeBits` tied down.  Its LCA has pins the
/// bitstream does not show, so what is held is that every net decoded is
/// part of one of XACT's, and every connection to a pin in use is there.
#[test]
fn a_tied_design_joins_nothing_xact_did_not() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/designs/tied/ff");
    let lca = Lca::parse(&fs::read_to_string(path.with_extension("lca")).expect("the tied design"));
    let bytes = fs::read(path.with_extension("bit")).expect("the bitstream");
    let design = Design::decode(&bytes, Part::Xc3042, Package::Pc84).expect("a sound bitstream");
    assert_eq!(design.unexplained, []);
    assert_eq!(design.unrouted, []);
    let pads: BTreeMap<&str, &str> = design
        .pad_pins
        .iter()
        .map(|(pad, pin)| (pin.as_str(), pad.as_str()))
        .collect();
    let mut net_of: BTreeMap<String, &str> = BTreeMap::new();
    for (name, pins) in &lca.nets {
        for pin in pins {
            let (block, port) = pin.split_once('.').expect("a pin");
            net_of.insert(
                format!("{}.{port}", pads.get(block).unwrap_or(&block)),
                name,
            );
        }
    }
    let mut joined = 0;
    let nets = design.nets.iter().map(|net| {
        [&net.sources, &net.destinations, &net.tied]
            .into_iter()
            .flatten()
            .collect()
    });
    let unloaded = design
        .unloaded
        .iter()
        .map(|output| output.tied.iter().chain([&output.pin]).collect());
    for pins in nets.chain(unloaded) {
        let pins: Vec<&String> = pins;
        let names: BTreeSet<Option<&&str>> = pins.iter().map(|pin| net_of.get(*pin)).collect();
        assert!(
            names.len() == 1 && !names.contains(&None),
            "{pins:?} are on {names:?}"
        );
        joined += pins.len();
    }
    assert!(joined > LEAST_TIED, "{joined} pins");
}

/// Designs that are not this project's to give, such as those of XACT's
/// application notes, which `derive/build_xapp.py` builds.
#[test]
#[ignore = "needs a directory of designs, in ROUTED_DESIGNS"]
fn designs_elsewhere_decode_to_what_xact_routed() {
    let directory = std::env::var_os("ROUTED_DESIGNS").expect("ROUTED_DESIGNS");
    let (count, failures) = check_all(Path::new(&directory));
    println!("{count} designs");
    assert!(
        count > 0 && failures.is_empty(),
        "{} disagreements:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Damage to a decoded design.
type Change = fn(&mut Design);

/// The checks above are worth something only if a wrong decode fails them.
#[test]
fn a_changed_design_disagrees() {
    let read = |name: &str| {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/designs")
            .join(name);
        (
            fs::read(path.with_extension("bit")).expect("a bitstream"),
            path,
        )
    };
    let (bytes, path) = read("ff");
    let lca =
        Lca::parse(&fs::read_to_string(path.with_extension("lca")).expect("the routed design"));
    let design = Design::decode(&bytes, Part::Xc3042, Package::Pc84).expect("a sound bitstream");
    let changes: [(&str, Change); 5] = [
        ("a net loses a pin", |design| {
            design.nets[0].destinations.pop();
        }),
        ("a net goes missing", |design| {
            design.nets.pop();
        }),
        ("a block's clock is inverted", |design| {
            let block = design.clbs.values_mut().next().expect("a block");
            block.clock_invert = !block.clock_invert;
        }),
        ("a function changes", |design| {
            for block in design.clbs.values_mut() {
                block.equations.f = Some("A*~A".to_owned());
                block.equations.g = Some("A*~A".to_owned());
            }
        }),
        ("an I/O block is gone", |design| {
            design.iobs.remove(0);
        }),
    ];
    assert_eq!(check(&lca, &design), Vec::<String>::new());
    for (what, change) in changes {
        let mut changed = design.clone();
        change(&mut changed);
        assert!(
            !check(&lca, &changed).is_empty(),
            "{what}, and nothing says so"
        );
    }
}
