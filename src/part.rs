//! The parts this crate knows.

use std::fmt;

/// A part family member's frames (data sheet, Version 3.1, 7-19 on).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub frames: usize,
    /// A frame's bits, its start and stop bits among them.
    pub frame_bits: usize,
}

impl Format {
    /// The bits of all the frames.
    #[must_use]
    pub fn data_bits(self) -> usize {
        self.frames * self.frame_bits
    }
}

/// A part whose bits are known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Xc3042,
    /// The XC3042A, whose bitstreams the XC3142A shares: every XC3042
    /// connection, and more.
    Xc3042A,
}

impl Part {
    #[must_use]
    pub fn format(self) -> Format {
        match self {
            Self::Xc3042 | Self::Xc3042A => Format {
                frames: 285,
                frame_bits: 108,
            },
        }
    }

    /// The rows of logic blocks, and the columns.
    #[must_use]
    pub fn array(self) -> (usize, usize) {
        match self {
            Self::Xc3042 | Self::Xc3042A => (12, 12),
        }
    }

    /// The part's table, `derive/make_tables.py`'s.
    pub(crate) fn table(self) -> &'static str {
        match self {
            Self::Xc3042 => include_str!("../tables/xc3042.txt"),
            Self::Xc3042A => include_str!("../tables/xc3042a.txt"),
        }
    }
}

impl fmt::Display for Part {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Xc3042 => "XC3042",
            Self::Xc3042A => "XC3042A/XC3142A",
        })
    }
}

/// A package whose pins are known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Package {
    /// The 84-pin PLCC (7-67).
    Pc84,
    /// The 100-pin PQFP (7-69).
    Pq100,
    /// The 132-pin PGA (7-70), which bonds every pad.
    Pg132,
}

impl Package {
    /// Its place among a table's `pad` record's packages.
    pub(crate) fn column(self) -> usize {
        match self {
            Self::Pc84 => 0,
            Self::Pq100 => 1,
            Self::Pg132 => 2,
        }
    }
}

impl fmt::Display for Package {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Pc84 => "PC84",
            Self::Pq100 => "PQ100",
            Self::Pg132 => "PG132",
        })
    }
}
