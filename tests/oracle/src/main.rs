// Copyright 2026 The zune-jpeg-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only
//! Writes JPEG streams and what `zune-jpeg` 0.5.17 decodes from each, with its SIMD paths turned off and on, and the
//! size that its `decode_headers` reads. Half of the streams are baseline ones from the crate `jpeg-encoder`: gray and
//! color, at random sizes and qualities, with 4:4:4, 4:2:2, 4:2:0, 4:4:0 and other sampling factors, restart
//! intervals, and standard or optimized Huffman tables. The other half are progressive: some from `jpeg-encoder`,
//! which uses spectral selection only, and most from `progressive.rs`, with successive approximation as well, in
//! libjpeg's scan script or a random one. A quarter are decoded to Luma rather than RGB, and a fifth are damaged:
//! a bit flipped, a byte changed, or the stream cut short. Each stream also says whether the crate `jpeg-decoder`
//! decodes it, as a second opinion on whether it is valid. The streams go to the file named, whose folder it makes.
//! With `example`, writes the image of the example to standard output instead.
mod progressive;

use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use std::io::Write;
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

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

/// Pixels with smooth gradients, edges and noise, so that every coefficient and both signs occur.
fn content(rng: &mut Rng, w: usize, h: usize, per: usize) -> Vec<u8> {
    let kind = rng.below(4);
    let base: Vec<u8> = (0..per).map(|_| rng.below(256) as u8).collect();
    let mut out = Vec::with_capacity(w * h * per);
    for y in 0..h {
        for x in 0..w {
            for c in 0..per {
                let v = match kind {
                    0 => (x * 255 / w) as u64 + c as u64 * 40,
                    1 => rng.below(256),
                    2 => {
                        if (x / 3 + y / 5) % 2 == 0 {
                            base[c] as u64
                        } else {
                            255 - base[c] as u64
                        }
                    }
                    _ => ((x * y + c * 31) as u64 * 7 + rng.below(16)) % 256,
                };
                out.push((v % 256) as u8);
            }
        }
    }
    out
}

fn make(rng: &mut Rng, progressive: bool) -> Vec<u8> {
    let w = 1 + if rng.coin(3) { rng.below(96) } else { rng.below(24) } as u16;
    let h = 1 + if rng.coin(3) { rng.below(72) } else { rng.below(24) } as u16;
    let gray = rng.coin(4);
    let mut out = Vec::new();
    let mut e = Encoder::new(&mut out, 1 + rng.below(100) as u8);
    let factors = [(1, 1), (2, 1), (2, 2), (1, 2), (4, 1), (1, 4), (4, 2), (2, 4), (4, 4)];
    let (fh, fv) = if rng.coin(2) { factors[rng.below(4) as usize] } else { factors[rng.below(9) as usize] };
    e.set_sampling_factor(SamplingFactor::from_factors(fh, fv).unwrap_or(SamplingFactor::F_2_2));
    if rng.coin(3) {
        e.set_restart_interval(1 + rng.below(8) as u16);
    }
    e.set_optimized_huffman_tables(rng.coin(2));
    let (color, per) = if gray { (ColorType::Luma, 1) } else { (ColorType::Rgb, 3) };
    let data = content(rng, w as usize, h as usize, per);
    if progressive && !rng.coin(4) {
        return progressive::encode(rng, &data, w as usize, h as usize, per, fh as usize, fv as usize, false);
    }
    if progressive {
        e.set_progressive_scans(2 + rng.below(12) as u8);
    }
    e.encode(&data, w, h, color).unwrap();
    out
}

fn headers(bytes: &[u8]) -> Option<(u16, u16, Vec<u8>)> {
    let mut d = JpegDecoder::new(ZCursor::new(bytes));
    d.decode_headers().ok()?;
    let (w, h) = d.dimensions()?;
    Some((w as u16, h as u16, Vec::new()))
}

fn decode(bytes: &[u8], simd: bool, luma: bool) -> Option<(u16, u16, Vec<u8>)> {
    let mut options = DecoderOptions::default().set_use_unsafe(simd);
    if luma {
        options = options.jpeg_set_out_colorspace(ColorSpace::Luma);
    }
    let mut d = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let pixels = d.decode().ok()?;
    let (w, h) = d.dimensions()?;
    Some((w as u16, h as u16, pixels))
}

fn put(out: &mut Vec<u8>, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
}

fn put_result(out: &mut Vec<u8>, r: &Option<(u16, u16, Vec<u8>)>) {
    match r {
        Some((w, h, px)) => {
            out.push(1);
            out.extend_from_slice(&w.to_le_bytes());
            out.extend_from_slice(&h.to_le_bytes());
            put(out, px);
        }
        None => out.push(0),
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("third") {
        // A third opinion on one stream: the pixels that the crate `jpeg-decoder` gives.
        let path = std::env::args().nth(2).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let mut d = jpeg_decoder::Decoder::new(bytes.as_slice());
        let px = d.decode().unwrap();
        std::fs::write(format!("{path}.third"), px).unwrap();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("example") {
        // The image of the example: 16 × 16 pixels of two gradients, at quality 90, with 4:2:0 sampling.
        let mut data = Vec::new();
        for y in 0..16u32 {
            for x in 0..16u32 {
                data.extend_from_slice(&[(x * 16) as u8, (y * 16) as u8, 128]);
            }
        }
        let mut out = Vec::new();
        let mut e = Encoder::new(&mut out, 90);
        e.set_sampling_factor(SamplingFactor::F_2_2);
        e.encode(&data, 16, 16, ColorType::Rgb).unwrap();
        let (w, h, px) = decode(&out, false, false).unwrap();
        eprintln!("{} bytes, {} x {}, first pixels {:?}, last {:?}", out.len(), w, h, &px[..6], &px[px.len() - 3..]);
        std::io::stdout().write_all(&out).unwrap();
        return;
    }
    let mut rng = Rng(0x2545f4914f6cdd1d);
    let n = 6000;
    let mut out = Vec::new();
    let (mut both, mut simd_differs, mut prog, mut invalid) = (0, 0, 0, 0);
    for k in 0..n {
        let progressive = k % 2 == 1;
        let mut bytes = make(&mut rng, progressive);
        if k % 5 == 4 {
            let start = 2 + rng.below(bytes.len() as u64 - 2) as usize;
            match rng.below(4) {
                0 => bytes[start] ^= 1 << rng.below(8),
                1 | 2 => bytes.truncate(start),
                _ => bytes[start] = rng.below(256) as u8,
            }
        }
        let luma = rng.coin(4);
        let scalar = decode(&bytes, false, luma);
        let simd = decode(&bytes, true, luma);
        if scalar.is_some() {
            both += 1;
            if progressive {
                prog += 1;
            }
        }
        if scalar != simd {
            simd_differs += 1;
        }
        // Whether a second decoder, `jpeg-decoder`, takes the stream as valid.
        let valid = std::panic::catch_unwind(|| jpeg_decoder::Decoder::new(bytes.as_slice()).decode().is_ok())
            .unwrap_or(false);
        if !valid {
            invalid += 1;
        }
        put(&mut out, &bytes);
        out.push(luma as u8 | (valid as u8) << 1);
        put_result(&mut out, &headers(&bytes));
        put_result(&mut out, &scalar);
        put_result(&mut out, &simd);
    }
    let path = std::path::PathBuf::from(std::env::args().nth(1).expect("the file to write"));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(&path, &out).unwrap();
    eprintln!(
        "oracle: {n} streams, {both} decoded by zune-jpeg 0.5.17 ({prog} of them progressive), {simd_differs} where its SIMD paths give other pixels, {invalid} that jpeg-decoder refuses"
    );
}
