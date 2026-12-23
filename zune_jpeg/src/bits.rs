// Copyright 2026 The zune-jpeg-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only
//! The bits of an entropy-coded segment, most significant first. Each byte comes from `jpeg_math::segment_byte`,
//! which is proved to undo the byte stuffing of F.1.2.3 and to stop at a marker. As in `zune-jpeg`, reads past a
//! marker or past the end of the data give zeros.

pub(crate) struct BitReader<'a> {
    data: &'a [u8],
    pub(crate) pos: usize,
    buffer: u64,
    nbits: u32,
    /// The marker that ended the segment, once the reader has met one. `pos` then stands at its 0xFF.
    pub(crate) marker: Option<u8>,
    /// How many bytes of zeros the reader has made up past a marker or the end of the data, and how many of them
    /// past the end of the data.
    pub(crate) overread: usize,
    pub(crate) past_end: usize,
    /// Whether the decoder has taken bits past those before a marker, which `zune-jpeg` takes to mean that the data
    /// of this restart interval ran short.
    pub(crate) insufficient: bool,
}

impl<'a> BitReader<'a> {
    pub(crate) fn new(data: &'a [u8], pos: usize) -> BitReader<'a> {
        BitReader { data, pos, buffer: 0, nbits: 0, marker: None, overread: 0, past_end: 0, insufficient: false }
    }

    fn next_byte(&mut self) -> u64 {
        if self.marker.is_some() {
            self.overread += 1;
            return 0;
        }
        let (b, pos, m) = jpeg_math::segment_byte(self.data, self.pos);
        if self.pos >= self.data.len() {
            self.overread += 1;
            self.past_end += 1;
        }
        self.pos = pos;
        if m < 256 {
            self.marker = Some(m as u8);
            self.overread += 1;
        }
        b as u64
    }

    /// At least 57 bits in the buffer.
    fn fill(&mut self) {
        if self.marker.is_none() && self.nbits <= 32 {
            if let Some(v) = jpeg_math::four_bytes(self.data, self.pos) {
                self.buffer |= (v as u64) << (32 - self.nbits);
                self.nbits += 32;
                self.pos += 4;
            }
        }
        while self.nbits <= 56 {
            let b = self.next_byte();
            self.buffer |= b << (56 - self.nbits);
            self.nbits += 8;
        }
    }

    /// The next `n` bits, 0 to 32, without taking them.
    pub(crate) fn peek(&mut self, n: u32) -> u32 {
        if self.nbits < 32 {
            self.fill();
        }
        if n == 0 {
            return 0;
        }
        (self.buffer >> (64 - n)) as u32
    }

    pub(crate) fn drop_bits(&mut self, n: u32) {
        if self.nbits < n {
            self.fill();
        }
        if self.marker.is_some() && self.past_end == 0 && n as usize + self.overread * 8 > self.nbits as usize {
            self.insufficient = true;
        }
        if n >= 64 {
            self.buffer = 0;
        } else {
            self.buffer <<= n;
        }
        self.nbits -= if n > self.nbits { self.nbits } else { n };
    }

    pub(crate) fn get_bits(&mut self, n: u32) -> u32 {
        let v = self.peek(n);
        self.drop_bits(n);
        v
    }

    /// Whether bits of the data are still left, not only made-up zeros.
    pub(crate) fn has_data(&self) -> bool {
        self.nbits as usize >= self.overread * 8
    }

    /// Ends the segment at a restart: forgets the bits that are left, and steps over an RST marker if it is next.
    pub(crate) fn restart(&mut self) {
        self.buffer = 0;
        self.nbits = 0;
        self.overread = 0;
        self.insufficient = false;
        if self.marker.is_none() {
            // The bytes of the segment that the decoder didn't need, up to the marker after them.
            let mut k = self.pos;
            while k + 1 < self.data.len() && !(self.data[k] == 0xFF && self.data[k + 1] != 0 && self.data[k + 1] != 0xFF)
            {
                k += 1;
            }
            if k + 1 < self.data.len() {
                self.marker = Some(self.data[k + 1]);
                self.pos = k;
            } else {
                self.pos = self.data.len();
            }
        }
        match self.marker {
            Some(m) if (0xD0..=0xD7).contains(&m) => {
                self.pos += 2;
                self.marker = None;
            }
            _ => {}
        }
    }
}
