// Copyright 2026 The zune-jpeg-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only
//! Huffman tables (Annex C). `jpeg_math::canonical` refuses a table whose codes overflow; `jpeg_math::decode` is
//! proved to give DECODE of F.2.2.3 for the next 16 bits, with a table of 512 entries for codes of up to 9 bits that
//! `jpeg_math::lookup_table` is proved to build.

use crate::bits::BitReader;
use crate::DecodeErrors;

pub(crate) struct Table {
    counts: Vec<u8>,
    values: Vec<u8>,
    lookup: Vec<u32>,
}

impl Table {
    pub(crate) fn new(counts: &[u8], values: &[u8]) -> Result<Table, DecodeErrors> {
        if jpeg_math::canonical(counts).is_none() {
            return Err(DecodeErrors::HuffmanDecode("Bad Huffman Table"));
        }
        let lookup = jpeg_math::lookup_table(counts, values);
        Ok(Table { counts: counts.to_vec(), values: values.to_vec(), lookup })
    }

    /// The next symbol, or `None` for bits that start no code, which then stay unread.
    pub(crate) fn decode(&self, r: &mut BitReader) -> Option<u8> {
        let e = jpeg_math::decode(&self.lookup, &self.counts, &self.values, r.peek(16));
        if e == 0 {
            return None;
        }
        r.drop_bits(e >> 8);
        Some((e & 0xFF) as u8)
    }

    /// The next symbol of a baseline image: a code that isn't in the table takes 17 bits and gives the symbol 0, as
    /// `zune-jpeg` does.
    pub(crate) fn decode_baseline(&self, r: &mut BitReader) -> u8 {
        match self.decode(r) {
            Some(s) => s,
            None => {
                r.drop_bits(17);
                0
            }
        }
    }
}
