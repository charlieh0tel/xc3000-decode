//! `xc3000-decode`: a bitstream in, its design as JSON out.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, ValueEnum};
use xc3000_decode::design::Design;
use xc3000_decode::part::{Package, Part};

/// Decode the configuration bitstream of a Xilinx XC3042 or XC3042A.
///
/// Writes the design to standard output as JSON.  Exits with 1 if the
/// file is not a sound bitstream, and with 2 if it decodes but has bits
/// on that nothing explains.
#[derive(Debug, Parser)]
#[command(version = VERSION)]
struct Arguments {
    /// The bitstream: `MakeBits`'s .bit, or the raw bytes in either bit order.
    file: PathBuf,
    /// The part, if not to be told from the bitstream: an XC3042A's shows
    /// only in connections the XC3042 lacks.
    #[arg(long)]
    part: Option<PartName>,
    #[arg(long, default_value = "pc84")]
    package: PackageName,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum PartName {
    Xc3042,
    Xc3042a,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum PackageName {
    Pc84,
    Pq100,
    Pg132,
}

/// The version, and the commit a decode names.
const VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("XC3000_DECODE_COMMIT"),
    ")"
);
const NOT_DECODED: u8 = 1;
const UNEXPLAINED: u8 = 2;

fn main() -> ExitCode {
    match run(&Arguments::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(UNEXPLAINED),
        Err(message) => {
            eprintln!("xc3000-decode: {message}");
            ExitCode::from(NOT_DECODED)
        }
    }
}

/// Whether every bit that is on was explained.
fn run(arguments: &Arguments) -> Result<bool, String> {
    let bytes = fs::read(&arguments.file)
        .map_err(|error| format!("{}: {error}", arguments.file.display()))?;
    let package = match arguments.package {
        PackageName::Pc84 => Package::Pc84,
        PackageName::Pq100 => Package::Pq100,
        PackageName::Pg132 => Package::Pg132,
    };
    let design = match arguments.part {
        Some(PartName::Xc3042) => Design::decode(&bytes, Part::Xc3042, package),
        Some(PartName::Xc3042a) => Design::decode(&bytes, Part::Xc3042A, package),
        None => Design::decode_any(&bytes, package),
    }
    .map_err(|error| format!("{}: {error}", arguments.file.display()))?;
    let json = serde_json::to_string_pretty(&design).map_err(|error| error.to_string())?;
    println!("{json}");
    for message in &design.messages {
        eprintln!("xc3000-decode: {message}");
    }
    Ok(design.unexplained.is_empty())
}
