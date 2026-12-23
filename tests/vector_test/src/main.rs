// Copyright 2026 The zune-jpeg-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only
//! Decodes each stream that the oracle wrote and compares with what `zune-jpeg` 0.5.17 decoded, with its SIMD paths
//! off and on, and the size that `decode_headers` reads. Streams with an odd number are progressive, and every fifth
//! is damaged. A stream that `jpeg-decoder` refuses counts as damaged too. The counts are given for baseline and
//! progressive streams apart.
use zune_jpeg::{ColorSpace, DecoderOptions, JpegDecoder};

fn take<'a>(b: &mut &'a [u8]) -> &'a [u8] {
    let n = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
    let d = &b[4..4 + n];
    *b = &b[4 + n..];
    d
}

fn result(b: &mut &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let ok = b[0];
    *b = &b[1..];
    if ok == 0 {
        return None;
    }
    let w = u16::from_le_bytes([b[0], b[1]]) as usize;
    let h = u16::from_le_bytes([b[2], b[3]]) as usize;
    *b = &b[4..];
    Some((w, h, take(b).to_vec()))
}

fn headers(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut d = JpegDecoder::new(bytes);
    d.decode_headers().ok()?;
    let (w, h) = d.dimensions()?;
    Some((w, h, Vec::new()))
}

fn decode(bytes: &[u8], luma: bool) -> Option<(usize, usize, Vec<u8>)> {
    let options = if luma {
        DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma)
    } else {
        DecoderOptions::default()
    };
    let mut d = JpegDecoder::new_with_options(bytes, options);
    let pixels = d.decode().ok()?;
    let (w, h) = d.dimensions()?;
    Some((w, h, pixels))
}

struct Counts {
    total: usize,
    same: usize,
    damaged: usize,
    damaged_same: usize,
    refused: usize,
    different: usize,
    port_only: usize,
    crate_only: usize,
    simd_same: usize,
    undamaged_differ: usize,
    headers_same: usize,
    luma: usize,
    broken: usize,
}

fn zero() -> Counts {
    Counts {
        total: 0,
        same: 0,
        damaged: 0,
        damaged_same: 0,
        refused: 0,
        different: 0,
        port_only: 0,
        crate_only: 0,
        simd_same: 0,
        undamaged_differ: 0,
        headers_same: 0,
        luma: 0,
        broken: 0,
    }
}

fn report(name: &str, c: &Counts) {
    println!(
        "{name}: {} streams ({} damaged, {} of them only because jpeg-decoder refuses them; {} to Luma): {} decoded as zune-jpeg 0.5.17 decodes them ({} of them damaged), {} refused by both, {} with other pixels",
        c.total, c.damaged, c.broken, c.luma, c.same, c.damaged_same, c.refused, c.different
    );
    println!("  decoded by zune-jpeg only: {}, by the port only: {}", c.crate_only, c.port_only);
    println!("  the same as zune-jpeg with its SIMD paths on: {}", c.simd_same);
    println!("  the same size from decode_headers: {} of {}", c.headers_same, c.total);
    println!("  undamaged streams that differ: {} of {}", c.undamaged_differ, c.total - c.damaged);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let src = std::fs::read(&args[1]).unwrap();
    let mut b = src.as_slice();
    let mut counts = [zero(), zero()];
    let mut index = 0;
    while !b.is_empty() {
        let jpeg = take(&mut b);
        let luma = b[0] % 2 == 1;
        let valid = b[0] / 2 == 1;
        b = &b[1..];
        let want_headers = result(&mut b);
        let want = result(&mut b);
        let simd = result(&mut b);
        let damaged = index % 5 == 4 || !valid;
        let c = &mut counts[index % 2];
        c.total += 1;
        if luma {
            c.luma += 1;
        }
        if damaged {
            c.damaged += 1;
        }
        if !valid && index % 5 != 4 {
            c.broken += 1;
        }
        let got = decode(jpeg, luma);
        let got_headers = headers(jpeg);
        if got_headers == want_headers {
            c.headers_same += 1;
        } else if !damaged {
            eprintln!("stream {index}: decode_headers reads another size");
        }
        if args.len() > 3 && args[2] == format!("{index}") {
            std::fs::write(&args[3], jpeg).unwrap();
            if let Some((_, _, px)) = &want {
                std::fs::write(format!("{}.want", args[3]), px).unwrap();
            }
            if let Some((_, _, px)) = &got {
                std::fs::write(format!("{}.got", args[3]), px).unwrap();
            }
        }
        if got.is_some() && got == simd {
            c.simd_same += 1;
        }
        match (&want, &got) {
            (None, None) => c.refused += 1,
            (Some(a), Some(g)) if a == g => {
                c.same += 1;
                if damaged {
                    c.damaged_same += 1;
                }
            }
            (None, Some(_)) => c.port_only += 1,
            (Some(_), None) => c.crate_only += 1,
            _ => c.different += 1,
        }
        if want != got {
            if !damaged {
                c.undamaged_differ += 1;
            }
            if !damaged || c.different + c.port_only + c.crate_only <= 8 {
                eprintln!(
                    "stream {index} ({}{}{}): {}",
                    if index % 2 == 1 { "progressive" } else { "baseline" },
                    if damaged { ", damaged" } else { "" },
                    if luma { ", luma" } else { "" },
                    match (&want, &got) {
                        (None, Some(_)) => "decoded by the port only",
                        (Some(_), None) => "decoded by zune-jpeg only",
                        _ => "other pixels",
                    }
                );
            }
        }
        index += 1;
    }
    report("baseline", &counts[0]);
    report("progressive", &counts[1]);
}
