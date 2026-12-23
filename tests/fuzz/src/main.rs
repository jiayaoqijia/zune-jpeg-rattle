// Copyright 2026 The zune-jpeg-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only
//! Feeds the decoder damaged streams: each stream that the oracle wrote, with 1 to 8 random changes (bits flipped,
//! bytes set, cut short, bytes put in or taken out, a piece repeated), and random bytes after a start of image. Each
//! is decoded to RGB and to Luma, and its headers are read. A panic would end the program, so reaching the end means
//! none came; the time limit that the caller sets catches a decoder that doesn't stop. Streams whose frame asks for
//! more than 4,000,000 pixels are left out, to keep the run short; the decoder accepts up to 16,384 × 16,384.
use zune_jpeg::{ColorSpace, DecoderOptions, JpegDecoder};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            return 0;
        }
        self.next() % n
    }
}

fn take<'a>(b: &mut &'a [u8]) -> &'a [u8] {
    let n = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
    let d = &b[4..4 + n];
    *b = &b[4 + n..];
    d
}

fn skip_result(b: &mut &[u8]) {
    let ok = b[0];
    *b = &b[1..];
    if ok != 0 {
        *b = &b[4..];
        take(b);
    }
}

/// Whether a frame header in the stream asks for more than 4,000,000 pixels.
fn too_large(d: &[u8]) -> bool {
    let mut i = 0;
    while i + 8 < d.len() {
        if d[i] == 0xFF && (d[i + 1] & 0xF0) == 0xC0 && d[i + 1] != 0xC4 && d[i + 1] != 0xC8 && d[i + 1] != 0xCC {
            let h = ((d[i + 5] as usize) << 8) | d[i + 6] as usize;
            let w = ((d[i + 7] as usize) << 8) | d[i + 8] as usize;
            if w * h > 4_000_000 {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn mutate(rng: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut d = src.to_vec();
    let n = 1 + rng.below(8);
    let mut i = 0;
    while i < n && !d.is_empty() {
        let at = rng.below(d.len() as u64) as usize;
        match rng.below(7) {
            0 => d[at] ^= 1 << rng.below(8),
            1 => d[at] = rng.below(256) as u8,
            2 => d[at] = if rng.below(2) == 0 { 0xFF } else { 0 },
            3 => d.truncate(at),
            4 => d.insert(at, rng.below(256) as u8),
            5 => {
                d.remove(at);
            }
            _ => {
                let len = 1 + rng.below(64) as usize;
                let end = if at + len < d.len() { at + len } else { d.len() };
                let piece = d[at..end].to_vec();
                let to = rng.below(d.len() as u64) as usize;
                let mut k = 0;
                while k < piece.len() {
                    d.insert(to + k, piece[k]);
                    k += 1;
                }
            }
        }
        i += 1;
    }
    d
}

fn run(d: &[u8], counts: &mut [usize; 3]) {
    let mut a = JpegDecoder::new(d);
    if a.decode().is_ok() {
        counts[0] += 1;
    }
    let mut b = JpegDecoder::new_with_options(d, DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma));
    if b.decode().is_ok() {
        counts[1] += 1;
    }
    let mut c = JpegDecoder::new(d);
    if c.decode_headers().is_ok() {
        counts[2] += 1;
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let src = std::fs::read(&args[1]).unwrap();
    let rounds: usize = args[2].parse().unwrap();
    let mut streams: Vec<&[u8]> = Vec::new();
    let mut b = src.as_slice();
    while !b.is_empty() {
        streams.push(take(&mut b));
        b = &b[1..];
        skip_result(&mut b);
        skip_result(&mut b);
        skip_result(&mut b);
    }
    let mut rng = Rng(0x9e3779b97f4a7c15);
    let mut counts = [0usize; 3];
    let mut tried = 0;
    let mut round = 0;
    while round < rounds {
        let k = rng.below(streams.len() as u64) as usize;
        let d = if round % 10 == 9 {
            let mut r = vec![0xFF, 0xD8];
            let n = rng.below(400);
            let mut i = 0;
            while i < n {
                r.push(if rng.below(5) == 0 { 0xFF } else { rng.below(256) as u8 });
                i += 1;
            }
            r
        } else {
            mutate(&mut rng, streams[k])
        };
        if !too_large(&d) {
            run(&d, &mut counts);
            tried += 1;
        }
        round += 1;
        if round % 20000 == 0 {
            eprintln!("{round} rounds");
        }
    }
    println!(
        "fuzz: {tried} damaged streams decoded with no panic: {} to RGB, {} to Luma, {} headers read",
        counts[0], counts[1], counts[2]
    );
}
