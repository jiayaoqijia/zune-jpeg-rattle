// Copyright 2026 The zune-jpeg-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only
//! A writer of progressive JPEG streams (SOF2) for the oracle, with spectral selection and successive
//! approximation, first and refinement scans, as libjpeg's `jcphuff.c` encodes them. The coefficients come from a
//! floating-point DCT of the pixels; the Huffman tables are random but complete, with codes of 2 to 16 bits.

use crate::Rng;

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21,
    28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61,
    54, 47, 55, 62, 63,
];

struct Huff {
    counts: [u8; 16],
    values: Vec<u8>,
    code: [u16; 256],
    len: [u8; 256],
}

/// A random table with codes for every symbol in `symbols`, each 2 to 16 bits long; the code of all ones is left
/// out.
fn random_table(rng: &mut Rng, symbols: &[u8]) -> Huff {
    let mut order: Vec<u8> = symbols.to_vec();
    for i in (1..order.len()).rev() {
        let j = rng.below(i as u64 + 1) as usize;
        order.swap(i, j);
    }
    let mut budget: u64 = 65535;
    let mut lens = Vec::new();
    for (i, _) in order.iter().enumerate() {
        let left = (order.len() - i - 1) as u64;
        let lo: u32 = if symbols.len() > 40 { 5 } else { 2 };
        let mut l = lo + rng.below(17 - lo as u64) as u32;
        if rng.coin(2) {
            l = (lo + 2 + rng.below(6) as u32).min(16);
        }
        while l < 16 && budget < (1u64 << (16 - l)) + left {
            l += 1;
        }
        budget -= 1u64 << (16 - l);
        lens.push(l as u8);
    }
    let mut pairs: Vec<(u8, u8)> = lens.iter().cloned().zip(order.iter().cloned()).collect();
    pairs.sort_by_key(|p| p.0);
    let mut h = Huff { counts: [0; 16], values: Vec::new(), code: [0; 256], len: [0; 256] };
    let mut code: u32 = 0;
    let mut last = 1;
    for (l, s) in pairs {
        code <<= l - last;
        last = l;
        h.counts[l as usize - 1] += 1;
        h.values.push(s);
        h.code[s as usize] = code as u16;
        h.len[s as usize] = l;
        code += 1;
    }
    h
}

struct Bits {
    out: Vec<u8>,
    acc: u32,
    n: u32,
}

impl Bits {
    fn put(&mut self, v: u32, n: u32) {
        for i in (0..n).rev() {
            self.acc = (self.acc << 1) | ((v >> i) & 1);
            self.n += 1;
            if self.n == 8 {
                let b = self.acc as u8;
                self.out.push(b);
                if b == 0xFF {
                    self.out.push(0);
                }
                self.acc = 0;
                self.n = 0;
            }
        }
    }
    fn flush(&mut self) {
        if self.n > 0 {
            let k = 8 - self.n;
            self.put((1 << k) - 1, k);
        }
    }
    fn sym(&mut self, h: &Huff, s: u8) {
        assert!(h.len[s as usize] > 0, "symbol {s} not in table");
        self.put(h.code[s as usize] as u32, h.len[s as usize] as u32);
    }
}

fn bitlen(mut v: u32) -> u32 {
    let mut n = 0;
    while v > 0 {
        n += 1;
        v >>= 1;
    }
    n
}

/// One scan: the components it covers, the band, and the successive approximation.
#[derive(Clone)]
pub struct Scan {
    pub comps: Vec<usize>,
    pub ss: usize,
    pub se: usize,
    pub ah: usize,
    pub al: usize,
}

struct Comp {
    h: usize,
    v: usize,
    bw: usize,
    bh: usize,
    blocks: Vec<[i32; 64]>,
}

/// The state of the AC encoders of libjpeg across the blocks of a scan.
struct Ac {
    eobrun: u32,
    be: Vec<u8>,
}

impl Ac {
    fn emit_eobrun(&mut self, w: &mut Bits, t: &Huff) {
        if self.eobrun > 0 {
            let n = bitlen(self.eobrun) - 1;
            w.sym(t, (n << 4) as u8);
            if n > 0 {
                w.put(self.eobrun & ((1 << n) - 1), n);
            }
            self.eobrun = 0;
            for &b in &self.be {
                w.put(b as u32, 1);
            }
            self.be.clear();
        }
    }
}

fn dct(samples: &[f64; 64]) -> [f64; 64] {
    let mut out = [0f64; 64];
    for v in 0..8 {
        for u in 0..8 {
            let mut s = 0.0;
            for y in 0..8 {
                for x in 0..8 {
                    s += samples[y * 8 + x]
                        * (((2 * x + 1) as f64 * u as f64 * std::f64::consts::PI) / 16.0).cos()
                        * (((2 * y + 1) as f64 * v as f64 * std::f64::consts::PI) / 16.0).cos();
                }
            }
            let cu = if u == 0 { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
            let cv = if v == 0 { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
            out[v * 8 + u] = 0.25 * cu * cv * s;
        }
    }
    out
}

/// A scan script: libjpeg's standard one, or a random one with bands and successive approximation.
pub fn script(rng: &mut Rng, ncomp: usize, standard: bool) -> Vec<Scan> {
    let all: Vec<usize> = (0..ncomp).collect();
    if standard || rng.coin(3) {
        let one = |c: usize, ss, se, ah, al| Scan { comps: vec![c], ss, se, ah, al };
        let mut s = vec![Scan { comps: all.clone(), ss: 0, se: 0, ah: 0, al: 1 }, one(0, 1, 5, 0, 2)];
        for c in 1..ncomp {
            s.push(one(c, 1, 63, 0, 1));
        }
        s.push(one(0, 6, 63, 0, 2));
        s.push(one(0, 1, 63, 2, 1));
        s.push(Scan { comps: all.clone(), ss: 0, se: 0, ah: 1, al: 0 });
        for c in 1..ncomp {
            s.push(one(c, 1, 63, 1, 0));
        }
        s.push(one(0, 1, 63, 1, 0));
        return s;
    }
    let mut scans = Vec::new();
    // DC: all components together, or each alone, with the same successive approximation.
    let dc_al = rng.below(4) as usize;
    let together = rng.coin(2);
    let mut al = dc_al;
    loop {
        let ah = if al == dc_al { 0 } else { al + 1 };
        if together {
            scans.push(Scan { comps: all.clone(), ss: 0, se: 0, ah, al });
        } else {
            for c in 0..ncomp {
                scans.push(Scan { comps: vec![c], ss: 0, se: 0, ah, al });
            }
        }
        if al == 0 || rng.coin(4) {
            break;
        }
        al -= 1;
    }
    // AC: each component's band 1..=63 cut into pieces, each with its own successive approximation.
    let mut queues: Vec<Vec<Scan>> = Vec::new();
    for c in 0..ncomp {
        if rng.coin(12) {
            continue; // a component whose AC coefficients never come
        }
        let mut k = 1;
        while k <= 63 {
            let se = if rng.coin(3) { 63 } else { (k + rng.below(20) as usize).min(63) };
            let top = rng.below(5) as usize;
            let mut q = Vec::new();
            let mut a = top;
            loop {
                q.push(Scan { comps: vec![c], ss: k, se, ah: if a == top { 0 } else { a + 1 }, al: a });
                if a == 0 || rng.coin(5) {
                    break;
                }
                a -= 1;
            }
            queues.push(q);
            k = se + 1;
        }
    }
    while !queues.is_empty() {
        let i = rng.below(queues.len() as u64) as usize;
        scans.push(queues[i].remove(0));
        if queues[i].is_empty() {
            queues.remove(i);
        }
    }
    scans
}

/// A progressive stream of `pixels`, gray or RGB (`per` 1 or 3), with sampling `(fh, fv)` for the luma, in libjpeg's
/// scan script when `standard` holds and in one of the others otherwise.
#[allow(clippy::too_many_arguments)]
pub fn encode(
    rng: &mut Rng, pixels: &[u8], w: usize, h: usize, per: usize, fh: usize, fv: usize, standard: bool,
) -> Vec<u8> {
    let ncomp = per;
    let samp: Vec<(usize, usize)> = (0..ncomp).map(|c| if c == 0 { (fh, fv) } else { (1, 1) }).collect();
    let hmax = samp.iter().map(|s| s.0).max().unwrap();
    let vmax = samp.iter().map(|s| s.1).max().unwrap();
    let mcux = w.div_ceil(8 * hmax);
    let mcuy = h.div_ceil(8 * vmax);
    // The planes, in YCbCr, at full size.
    let mut planes = vec![vec![0f64; w * h]; ncomp];
    for i in 0..w * h {
        if per == 1 {
            planes[0][i] = pixels[i] as f64;
        } else {
            let (r, g, b) = (pixels[3 * i] as f64, pixels[3 * i + 1] as f64, pixels[3 * i + 2] as f64);
            planes[0][i] = 0.299 * r + 0.587 * g + 0.114 * b;
            planes[1][i] = -0.168736 * r - 0.331264 * g + 0.5 * b + 128.0;
            planes[2][i] = 0.5 * r - 0.418688 * g - 0.081312 * b + 128.0;
        }
    }
    let quality = if standard { 85 } else { 1 + rng.below(100) as u32 };
    let mut qt = [[0u16; 64]; 2];
    for t in 0..2 {
        for k in 0..64 {
            let base = 16 + (k as u32 % 8 + k as u32 / 8) * (4 + 4 * t as u32);
            let s = if quality < 50 { 5000 / quality } else { 200 - 2 * quality };
            qt[t][k] = ((base * s + 50) / 100).clamp(1, 255) as u16;
        }
    }
    let mut comps = Vec::new();
    for c in 0..ncomp {
        let (ch, cv) = samp[c];
        let bw = mcux * ch;
        let bh = mcuy * cv;
        let (sx, sy) = (hmax / ch, vmax / cv);
        let q = &qt[if c == 0 { 0 } else { 1 }];
        let mut blocks = Vec::with_capacity(bw * bh);
        for by in 0..bh {
            for bx in 0..bw {
                let mut s = [0f64; 64];
                for y in 0..8 {
                    for x in 0..8 {
                        // The average of the samples that this one covers, with the edges repeated.
                        let mut t = 0.0;
                        for yy in 0..sy {
                            for xx in 0..sx {
                                let px = ((bx * 8 + x) * sx + xx).min(w - 1);
                                let py = ((by * 8 + y) * sy + yy).min(h - 1);
                                t += planes[c][py * w + px];
                            }
                        }
                        s[y * 8 + x] = t / (sx * sy) as f64 - 128.0;
                    }
                }
                let f = dct(&s);
                let mut b = [0i32; 64];
                for k in 0..64 {
                    b[k] = (f[k] / q[k] as f64).round() as i32;
                }
                blocks.push(b);
            }
        }
        comps.push(Comp { h: ch, v: cv, bw, bh, blocks });
    }
    let restart = if !standard && rng.coin(3) { 1 + rng.below(6) as usize } else { 0 };
    let scans = script(rng, ncomp, standard);

    let mut out = vec![0xFF, 0xD8];
    let seg = |out: &mut Vec<u8>, m: u8, body: &[u8]| {
        out.extend_from_slice(&[0xFF, m]);
        out.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(body);
    };
    seg(&mut out, 0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    for t in 0..2 {
        let mut b = vec![t as u8];
        for k in 0..64 {
            b.push(qt[t][ZIGZAG[k]] as u8);
        }
        seg(&mut out, 0xDB, &b);
    }
    let mut sof = vec![8];
    sof.extend_from_slice(&(h as u16).to_be_bytes());
    sof.extend_from_slice(&(w as u16).to_be_bytes());
    sof.push(ncomp as u8);
    for c in 0..ncomp {
        sof.extend_from_slice(&[c as u8 + 1, ((samp[c].0 << 4) | samp[c].1) as u8, if c == 0 { 0 } else { 1 }]);
    }
    seg(&mut out, 0xC2, &sof);
    if restart > 0 {
        seg(&mut out, 0xDD, &(restart as u16).to_be_bytes());
    }
    let dc_symbols: Vec<u8> = (0..=15).collect();
    let ac_symbols: Vec<u8> = (0..=255).collect();
    let dc_tables: Vec<Huff> = (0..2).map(|_| random_table(rng, &dc_symbols)).collect();
    for scan in &scans {
        // A fresh AC table for each AC scan, and the DC tables once.
        let ac = random_table(rng, &ac_symbols);
        if scan.ss == 0 && std::ptr::eq(scan, &scans[0]) {
            for (i, t) in dc_tables.iter().enumerate() {
                let mut b = vec![i as u8];
                b.extend_from_slice(&t.counts);
                b.extend_from_slice(&t.values);
                seg(&mut out, 0xC4, &b);
            }
        }
        if scan.ss > 0 {
            let mut b = vec![0x10];
            b.extend_from_slice(&ac.counts);
            b.extend_from_slice(&ac.values);
            seg(&mut out, 0xC4, &b);
        }
        let mut sos = vec![scan.comps.len() as u8];
        for &c in &scan.comps {
            sos.extend_from_slice(&[c as u8 + 1, if c == 0 { 0x00 } else { 0x10 }]);
        }
        sos.extend_from_slice(&[scan.ss as u8, scan.se as u8, ((scan.ah << 4) | scan.al) as u8]);
        seg(&mut out, 0xDA, &sos);
        let mut wr = Bits { out: Vec::new(), acc: 0, n: 0 };
        write_scan(&mut wr, &comps, scan, &dc_tables, &ac, restart, mcux, mcuy, w, h, hmax, vmax);
        wr.flush();
        out.extend_from_slice(&wr.out);
    }
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

#[allow(clippy::too_many_arguments)]
fn write_scan(
    wr: &mut Bits, comps: &[Comp], scan: &Scan, dc_tables: &[Huff], ac: &Huff, restart: usize, mcux: usize,
    mcuy: usize, w: usize, h: usize, hmax: usize, vmax: usize,
) {
    let mut pred = vec![0i32; comps.len()];
    let mut st = Ac { eobrun: 0, be: Vec::new() };
    // The blocks of the scan, in order, each a unit of the restart interval or a part of one.
    let mut units: Vec<Vec<(usize, usize)>> = Vec::new();
    if scan.comps.len() == 1 {
        let c = scan.comps[0];
        let cw = (w * comps[c].h).div_ceil(hmax).div_ceil(8);
        let ch = (h * comps[c].v).div_ceil(vmax).div_ceil(8);
        for by in 0..ch {
            for bx in 0..cw {
                units.push(vec![(c, by * comps[c].bw + bx)]);
            }
        }
    } else {
        for my in 0..mcuy {
            for mx in 0..mcux {
                let mut u = Vec::new();
                for &c in &scan.comps {
                    for y in 0..comps[c].v {
                        for x in 0..comps[c].h {
                            u.push((c, (my * comps[c].v + y) * comps[c].bw + mx * comps[c].h + x));
                        }
                    }
                }
                units.push(u);
            }
        }
    }
    let _ = comps.iter().map(|c| c.bh).count();
    let mut rst = 0u8;
    for (i, u) in units.iter().enumerate() {
        if restart > 0 && i > 0 && i % restart == 0 {
            if scan.ss > 0 {
                st.emit_eobrun(wr, ac);
            }
            wr.flush();
            wr.out.extend_from_slice(&[0xFF, 0xD0 + rst]);
            rst = (rst + 1) % 8;
            pred.iter_mut().for_each(|p| *p = 0);
        }
        for &(c, b) in u {
            let block = &comps[c].blocks[b];
            if scan.ss == 0 {
                let t = &dc_tables[if c == 0 { 0 } else { 1 }];
                if scan.ah == 0 {
                    let v = block[0] >> scan.al;
                    let diff = v - pred[c];
                    pred[c] = v;
                    let (mag, bits) = if diff < 0 { (-diff, diff - 1) } else { (diff, diff) };
                    let n = bitlen(mag as u32);
                    wr.sym(t, n as u8);
                    if n > 0 {
                        wr.put(bits as u32 & ((1 << n) - 1), n);
                    }
                } else {
                    wr.put(((block[0] >> scan.al) & 1) as u32, 1);
                }
            } else if scan.ah == 0 {
                ac_first(wr, &mut st, ac, block, scan);
            } else {
                ac_refine(wr, &mut st, ac, block, scan);
            }
        }
    }
    if scan.ss > 0 {
        st.emit_eobrun(wr, ac);
    }
}

fn ac_first(wr: &mut Bits, st: &mut Ac, t: &Huff, block: &[i32; 64], s: &Scan) {
    let mut r = 0;
    for k in s.ss..=s.se {
        let c = block[ZIGZAG[k]];
        let (mag, bits) = if c < 0 {
            let m = (-c) >> s.al;
            (m, !m)
        } else {
            let m = c >> s.al;
            (m, m)
        };
        if mag == 0 {
            r += 1;
            continue;
        }
        st.emit_eobrun(wr, t);
        while r > 15 {
            wr.sym(t, 0xF0);
            r -= 16;
        }
        let n = bitlen(mag as u32);
        wr.sym(t, ((r << 4) + n) as u8);
        wr.put(bits as u32 & ((1 << n) - 1), n);
        r = 0;
    }
    if r > 0 {
        st.eobrun += 1;
        if st.eobrun == 0x7FFF {
            st.emit_eobrun(wr, t);
        }
    }
}

fn ac_refine(wr: &mut Bits, st: &mut Ac, t: &Huff, block: &[i32; 64], s: &Scan) {
    let mut abs = [0i32; 64];
    let mut eob = 0;
    for k in s.ss..=s.se {
        abs[k] = block[ZIGZAG[k]].abs() >> s.al;
        if abs[k] == 1 {
            eob = k;
        }
    }
    let mut r = 0;
    let mut br: Vec<u8> = Vec::new();
    for k in s.ss..=s.se {
        let a = abs[k];
        if a == 0 {
            r += 1;
            continue;
        }
        while r > 15 && k <= eob {
            st.emit_eobrun(wr, t);
            wr.sym(t, 0xF0);
            r -= 16;
            for &b in &br {
                wr.put(b as u32, 1);
            }
            br.clear();
        }
        if a > 1 {
            br.push((a & 1) as u8);
            continue;
        }
        st.emit_eobrun(wr, t);
        wr.sym(t, ((r << 4) + 1) as u8);
        wr.put(if block[ZIGZAG[k]] < 0 { 0 } else { 1 }, 1);
        for &b in &br {
            wr.put(b as u32, 1);
        }
        br.clear();
        r = 0;
    }
    if r > 0 || !br.is_empty() {
        st.eobrun += 1;
        st.be.extend_from_slice(&br);
        if st.eobrun == 0x7FFF || st.be.len() > 1000 - 64 + 1 {
            st.emit_eobrun(wr, t);
        }
    }
}
