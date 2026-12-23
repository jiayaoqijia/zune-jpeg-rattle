// Copyright 2026 The zune-jpeg-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only

// Writes three 512 × 512 photograph-like images as JPEG at quality 85 into the folder given, if any: baseline color
// with 4:2:0 sampling, written by `jpeg-encoder`; the same pixels as a progressive image in libjpeg's scan script,
// with spectral selection and successive approximation, written by the oracle's `progressive.rs`; and baseline gray.
// Then it times reading each with `zune-jpeg` 0.5.17, with its default options and with its SIMD paths off: the
// best of 15.
#[path = "../../../tests/oracle/src/progressive.rs"]
mod progressive;

use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use std::hint::black_box;
use std::time::Instant;
use zune_core::bytestream::ZCursor;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

const SIDE: u16 = 512;
const RUNS: usize = 15;

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn coin(&mut self, k: u64) -> bool {
        self.below(k) == 0
    }
}

fn image() -> Vec<u8> {
    let mut state: u32 = 20261223;
    let mut out = Vec::new();
    for y in 0..SIDE as u32 {
        for x in 0..SIDE as u32 {
            state = state.wrapping_mul(1103515245).wrapping_add(12345);
            let noise = (state >> 16) % 8;
            out.push(((x + noise) / 2) as u8);
            out.push(((y + noise) / 2) as u8);
            out.push(((x + y) / 4) as u8);
        }
    }
    out
}

fn time(bytes: &[u8], simd: bool) -> (u64, u64) {
    let mut best = u64::MAX;
    let mut sum = 0;
    for _ in 0..RUNS {
        let start = Instant::now();
        let options = DecoderOptions::default().set_use_unsafe(simd);
        let mut d = JpegDecoder::new_with_options(ZCursor::new(black_box(bytes)), options);
        let pixels = d.decode().unwrap();
        best = best.min(start.elapsed().as_nanos() as u64);
        sum = pixels.iter().map(|&p| p as u64).sum();
    }
    (best, sum)
}

fn main() {
    let rgb = image();
    let gray: Vec<u8> = rgb.chunks(3).map(|p| p[0]).collect();
    let mut baseline = Vec::new();
    let mut e = Encoder::new(&mut baseline, 85);
    e.set_sampling_factor(SamplingFactor::F_2_2);
    e.encode(&rgb, SIDE, SIDE, ColorType::Rgb).unwrap();
    let progressive = progressive::encode(&mut Rng(7), &rgb, SIDE as usize, SIDE as usize, 3, 2, 2, true);
    let mut luma = Vec::new();
    Encoder::new(&mut luma, 85).encode(&gray, SIDE, SIDE, ColorType::Luma).unwrap();
    let files = [("baseline 4:2:0", &baseline), ("progressive 4:2:0", &progressive), ("baseline gray", &luma)];
    if let Some(dir) = std::env::args().nth(1) {
        std::fs::create_dir_all(&dir).unwrap();
        for (i, (_, b)) in files.iter().enumerate() {
            std::fs::write(format!("{dir}/{i}.jpg"), b).unwrap();
        }
    }
    for (name, b) in files {
        let (t, sum) = time(b, true);
        let (slow, _) = time(b, false);
        println!(
            "{:<20} {:>8} bytes {:>8} µs, with its SIMD paths off {:>8} µs   sum of the pixels {}",
            name,
            b.len(),
            t / 1000,
            slow / 1000,
            sum
        );
    }
}
