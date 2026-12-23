// Copyright 2026 The zune-jpeg-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only

// Reads the three 512 × 512 JPEG images in the folder given, which bench/rust writes and times with `zune-jpeg`:
// baseline 4:2:0, progressive 4:2:0 and baseline gray. Prints the best time of 15 for each and a sum of the pixels.
use std::hint::black_box;
use std::time::Instant;
use zune_jpeg::JpegDecoder;

const RUNS: usize = 15;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let names = ["baseline 4:2:0", "progressive 4:2:0", "baseline gray"];
    let mut i = 0;
    while i < 3 {
        let bytes = std::fs::read(format!("{}/{i}.jpg", args[1])).unwrap();
        let mut best = u64::MAX;
        let mut sum: u64 = 0;
        let mut run = 0;
        while run < RUNS {
            let start = Instant::now();
            let mut d = JpegDecoder::new(black_box(&bytes));
            let pixels = d.decode().unwrap();
            best = best.min(start.elapsed().as_nanos() as u64);
            sum = 0;
            let mut k = 0;
            while k < pixels.len() {
                sum += pixels[k] as u64;
                k += 1;
            }
            run += 1;
        }
        println!("{:<20} {:>8} bytes {:>8} µs   sum of the pixels {}", names[i], bytes.len(), best / 1000, sum);
        i += 1;
    }
}
