// Copyright 2026 The zune-jpeg-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only
//! The decoder: markers (Annex B), the scans of a sequential image (Annex F), and, after the last scan, the IDCT, the
//! upsampling of each component to the full size and the conversion to RGB, as `zune-jpeg` 0.5 does them.

use crate::bits::BitReader;
use crate::huffman::Table;
use crate::idct::{samples, samples16};
use crate::{ColorSpace, DecodeErrors, DecoderOptions};

/// The coefficients that libjpeg's smoothing of progressive blocks estimates, in zigzag order: DC and the first nine
/// AC coefficients, at their positions in the block.
const SMOOTHING: [usize; 10] = [0, 1, 8, 16, 9, 2, 3, 10, 17, 24];

/// The most scans of a progressive image that the decoder reads, as `zune-jpeg` does by default: each one walks the
/// whole image.
const MAX_SCANS: usize = 100;

/// The largest width and height that the decoder accepts, those of `zune-jpeg` by default.
const MAX_DIMENSION: usize = 1 << 14;

struct Component {
    id: u8,
    h: usize,
    v: usize,
    tq: usize,
    dc: usize,
    ac: usize,
    pred: i32,
    /// The quantizers in natural order, as they were when the component's last scan began.
    q: [i32; 64],
    /// The coefficients of every block of the padded plane, 64 to a block, row after row of blocks: in i32 for a
    /// sequential image, in i16 for a progressive one, as the crate keeps them.
    coeffs: Vec<[i32; 64]>,
    coeffs16: Vec<[i16; 64]>,
    /// For a progressive image, the Al of the last scan of each coefficient, or -1 before its first, and those of
    /// the first ten before the last scan of the component.
    bits: [i8; 64],
    prev_bits: [i8; 10],
    /// The padded plane's width and height in blocks.
    bw: usize,
    bh: usize,
}

/// The parameters of a progressive scan (G.1.1.1): the band `ss ..= se`, and the successive approximation.
struct Progression {
    ss: usize,
    se: usize,
    ah: usize,
    al: usize,
}

/// A decoder of one JPEG stream.
pub struct JpegDecoder<'a> {
    data: &'a [u8],
    options: DecoderOptions,
    progressive: bool,
    eobrun: usize,
    /// A progressive image whose data broke or ended in a scan: the scans after it are not read.
    stopped: bool,
    /// Where the markers after the headers start, once `decode_headers` has read them.
    after_headers: usize,
    headers: bool,
    /// The number of scans read.
    scans: usize,
    /// The last row of MCUs (or of blocks over the vertical sampling, in a scan of one component) of the last scan
    /// read that had data, and whether that scan was the first.
    last_good_row: usize,
    first_scan: bool,
    width: usize,
    height: usize,
    components: Vec<Component>,
    qt: Vec<[i32; 64]>,
    qt_set: [bool; 4],
    dc_tables: Vec<Option<Table>>,
    ac_tables: Vec<Option<Table>>,
    restart: usize,
    h_max: usize,
    v_max: usize,
    mcu_x: usize,
    mcu_y: usize,
    jfif: bool,
    adobe: Option<u8>,
    decoded: bool,
}

fn be16(d: &[u8], i: usize) -> Result<usize, DecodeErrors> {
    if i + 1 >= d.len() {
        return Err(DecodeErrors::ExhaustedData);
    }
    Ok(((d[i] as usize) << 8) | d[i + 1] as usize)
}

impl<'a> JpegDecoder<'a> {
    /// A decoder of the stream in `data`, which gives RGB.
    pub fn new(data: &'a [u8]) -> JpegDecoder<'a> {
        JpegDecoder::new_with_options(data, DecoderOptions::default())
    }

    /// A decoder of the stream in `data` with `options`, such as the colorspace of the output.
    pub fn new_with_options(data: &'a [u8], options: DecoderOptions) -> JpegDecoder<'a> {
        JpegDecoder {
            data,
            options,
            progressive: false,
            eobrun: 0,
            stopped: false,
            after_headers: 0,
            headers: false,
            scans: 0,
            last_good_row: 0,
            first_scan: true,
            width: 0,
            height: 0,
            components: Vec::new(),
            qt: vec![[0; 64], [0; 64], [0; 64], [0; 64]],
            qt_set: [false; 4],
            dc_tables: vec![None, None, None, None],
            ac_tables: vec![None, None, None, None],
            restart: 0,
            h_max: 1,
            v_max: 1,
            mcu_x: 0,
            mcu_y: 0,
            jfif: false,
            adobe: None,
            decoded: false,
        }
    }

    /// The width and height of the image, once its headers are read.
    pub fn dimensions(&self) -> Option<(usize, usize)> {
        if self.headers || self.decoded {
            Some((self.width, self.height))
        } else {
            None
        }
    }

    /// The colorspace of the pixels that `decode` gives: RGB, or Luma when the options ask for it.
    pub fn output_colorspace(&self) -> ColorSpace {
        self.options.out
    }

    /// Reads the markers up to the first scan: the frame, the tables and the application markers, after which
    /// `dimensions` gives the size of the image.
    pub fn decode_headers(&mut self) -> Result<(), DecodeErrors> {
        if self.headers {
            return Ok(());
        }
        let d = self.data;
        if d.len() < 2 || d[0] != 0xFF || d[1] != 0xD8 {
            return Err(DecodeErrors::Format("no start of image"));
        }
        let pos = self.markers(2, true)?;
        if self.components.is_empty() {
            return Err(DecodeErrors::Format("no frame"));
        }
        self.after_headers = pos;
        self.headers = true;
        Ok(())
    }

    /// The pixels of the image, row after row: three bytes of RGB to a pixel, as `zune-jpeg` gives them by default,
    /// with all three equal for a gray image; or one byte of Luma when the options ask for it.
    pub fn decode(&mut self) -> Result<Vec<u8>, DecodeErrors> {
        self.decode_headers()?;
        if self.options.out == ColorSpace::Luma && self.components.len() == 3 && self.is_rgb() {
            return Err(DecodeErrors::Unsupported("RGB images can't be given as Luma"));
        }
        self.markers(self.after_headers, false)?;
        let pixels = self.finish()?;
        self.decoded = true;
        Ok(pixels)
    }

    /// Reads markers from `pos`, up to the first scan when `headers` holds, else to the end of the image, and gives
    /// the position where it stopped.
    fn markers(&mut self, start: usize, headers: bool) -> Result<usize, DecodeErrors> {
        let d = self.data;
        let mut pos = start;
        loop {
            // The next marker, after any fill bytes, or the end of the data.
            while pos < d.len() && d[pos] != 0xFF {
                pos += 1;
            }
            while pos + 1 < d.len() && d[pos + 1] == 0xFF {
                pos += 1;
            }
            if pos + 1 >= d.len() {
                if self.scans == 0 {
                    return Err(DecodeErrors::ExhaustedData);
                }
                break;
            }
            let m = d[pos + 1];
            if m == 0xDA && headers {
                return Ok(pos);
            }
            pos += 2;
            if m == 0xD9 {
                break;
            }
            if (0xD0..=0xD7).contains(&m) || m == 0x01 || m == 0x00 {
                continue;
            }
            if m == 0xD8 {
                return Err(DecodeErrors::Format("a second start of image"));
            }
            let len = match be16(d, pos) {
                Ok(l) => l,
                Err(e) => {
                    if self.progressive && self.scans > 0 {
                        break;
                    }
                    return Err(e);
                }
            };
            if len < 2 || pos + len > d.len() {
                if self.progressive && self.scans > 0 {
                    break;
                }
                return Err(DecodeErrors::ExhaustedData);
            }
            let body = &d[pos + 2..pos + len];
            let step = match m {
                0xC0 | 0xC1 => self.frame(body, false),
                0xC2 => self.frame(body, true),
                0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF => {
                    Err(DecodeErrors::Unsupported("only Huffman-coded sequential and progressive images are decoded"))
                }
                0xC4 => self.huffman(body),
                0xDB => self.quant(body),
                0xDD => {
                    if body.len() != 2 {
                        Err(DecodeErrors::Format("bad DRI length"))
                    } else {
                        self.restart = ((body[0] as usize) << 8) | body[1] as usize;
                        Ok(())
                    }
                }
                0xE0 => {
                    if body.len() >= 5 && &body[0..5] == b"JFIF\0" {
                        self.jfif = true;
                    }
                    Ok(())
                }
                0xEE => {
                    if body.len() >= 12 && &body[0..5] == b"Adobe" {
                        self.adobe = Some(body[11]);
                    }
                    Ok(())
                }
                0xDA => {
                    match self.scan(body, pos + len) {
                        Ok(after) => {
                            pos = after;
                            if self.stopped {
                                break;
                            }
                            self.scans += 1;
                            if self.progressive && self.scans > MAX_SCANS {
                                return Err(DecodeErrors::Format("too many scans"));
                            }
                            continue;
                        }
                        Err(e) => Err(e),
                    }
                }
                _ => Ok(()),
            };
            if let Err(e) = step {
                // A progressive image keeps the scans before a broken marker, as `zune-jpeg` does.
                if self.progressive && self.scans > 0 {
                    break;
                }
                return Err(e);
            }
            pos += len;
        }
        Ok(pos)
    }

    /// Whether three components are R, G and B rather than Y, Cb and Cr (the rules of libjpeg).
    fn is_rgb(&self) -> bool {
        self.components.len() == 3
            && !self.jfif
            && (self.adobe == Some(0)
                || (self.adobe.is_none()
                    && self.components[0].id == b'R'
                    && self.components[1].id == b'G'
                    && self.components[2].id == b'B'))
    }

    fn frame(&mut self, b: &[u8], progressive: bool) -> Result<(), DecodeErrors> {
        if !self.components.is_empty() {
            return Err(DecodeErrors::Format("two start of frame markers"));
        }
        if b.len() < 6 {
            return Err(DecodeErrors::ExhaustedData);
        }
        if b[0] != 8 {
            return Err(DecodeErrors::Unsupported("only 8-bit samples are decoded"));
        }
        let height = be16(b, 1)?;
        let width = be16(b, 3)?;
        if width > MAX_DIMENSION {
            return Err(DecodeErrors::LargeDimensions(width));
        }
        if height > MAX_DIMENSION {
            return Err(DecodeErrors::LargeDimensions(height));
        }
        if width == 0 {
            return Err(DecodeErrors::Format("zero width"));
        }
        if height == 0 {
            return Err(DecodeErrors::Unsupported("a height given by a DNL marker"));
        }
        let n = b[5] as usize;
        if n == 0 || b.len() != 6 + 3 * n {
            return Err(DecodeErrors::Format("bad start of frame length"));
        }
        if n != 1 && n != 3 {
            return Err(DecodeErrors::Unsupported("only gray and three-component images are decoded"));
        }
        let mut i = 0;
        while i < n {
            let id = b[6 + 3 * i];
            let h = (b[7 + 3 * i] >> 4) as usize;
            let v = (b[7 + 3 * i] & 15) as usize;
            let tq = b[8 + 3 * i] as usize;
            if h == 0 || h > 4 || v == 0 || v > 4 {
                return Err(DecodeErrors::Format("bad sampling factor"));
            }
            if tq > 3 {
                return Err(DecodeErrors::Format("bad quantization table number"));
            }
            self.components.push(Component {
                id,
                h,
                v,
                tq,
                dc: 0,
                ac: 0,
                pred: 0,
                coeffs: Vec::new(),
                coeffs16: Vec::new(),
                bits: [-1; 64],
                prev_bits: [-1; 10],
                q: [0; 64],
                bw: 0,
                bh: 0,
            });
            i += 1;
        }
        let mut h_max = 1;
        let mut v_max = 1;
        let mut k = 0;
        while k < n {
            if self.components[k].h > h_max {
                h_max = self.components[k].h;
            }
            if self.components[k].v > v_max {
                v_max = self.components[k].v;
            }
            k += 1;
        }
        let mut k = 0;
        while k < n {
            let c = &self.components[k];
            if h_max % c.h != 0 || v_max % c.v != 0 {
                return Err(DecodeErrors::Unsupported("sampling factors that don't divide the largest"));
            }
            k += 1;
        }
        self.width = width;
        self.height = height;
        self.h_max = h_max;
        self.v_max = v_max;
        self.mcu_x = (width + 8 * h_max - 1) / (8 * h_max);
        self.mcu_y = (height + 8 * v_max - 1) / (8 * v_max);
        let mut k = 0;
        while k < n {
            let bw = self.mcu_x * self.components[k].h;
            let bh = self.mcu_y * self.components[k].v;
            self.components[k].bw = bw;
            self.components[k].bh = bh;
            if progressive {
                self.components[k].coeffs16 = vec![[0; 64]; bw * bh];
            } else {
                self.components[k].coeffs = vec![[0; 64]; bw * bh];
            }
            k += 1;
        }
        self.progressive = progressive;
        Ok(())
    }

    fn huffman(&mut self, b: &[u8]) -> Result<(), DecodeErrors> {
        let mut p = 0;
        while b.len() - p > 16 {
            let info = b[p];
            let class = info >> 4;
            let index = (info & 15) as usize;
            if index > 3 || class > 1 {
                return Err(DecodeErrors::HuffmanDecode("bad DHT class or index"));
            }
            let counts = &b[p + 1..p + 17];
            let mut sum = 0;
            let mut l = 0;
            while l < 16 {
                sum += counts[l] as usize;
                l += 1;
            }
            if sum > 256 || sum > b.len() - p - 17 {
                return Err(DecodeErrors::HuffmanDecode("excessive Huffman table"));
            }
            let values = &b[p + 17..p + 17 + sum];
            let table = Table::new(counts, values)?;
            if class == 0 {
                self.dc_tables[index] = Some(table);
            } else {
                self.ac_tables[index] = Some(table);
            }
            p += 17 + sum;
        }
        if p != b.len() {
            return Err(DecodeErrors::HuffmanDecode("bogus Huffman table definition"));
        }
        Ok(())
    }

    fn quant(&mut self, b: &[u8]) -> Result<(), DecodeErrors> {
        let mut p = 0;
        while p < b.len() {
            let pq = b[p] >> 4;
            let tq = (b[p] & 15) as usize;
            if tq > 3 || pq > 1 {
                return Err(DecodeErrors::Format("bad DQT table"));
            }
            let size = if pq == 0 { 64 } else { 128 };
            if b.len() - p - 1 < size {
                return Err(DecodeErrors::ExhaustedData);
            }
            let mut t = [0i32; 64];
            let mut k = 0;
            while k < 64 {
                let q = if pq == 0 { b[p + 1 + k] as i32 } else { be16(b, p + 1 + 2 * k)? as i32 };
                t[jpeg_math::zz(k)] = q;
                k += 1;
            }
            self.qt[tq] = t;
            self.qt_set[tq] = true;
            p += 1 + size;
        }
        Ok(())
    }

    /// Decodes one scan, whose header is `b` and whose data starts at `start`, and gives the position after it.
    fn scan(&mut self, b: &[u8], start: usize) -> Result<usize, DecodeErrors> {
        if self.components.is_empty() {
            return Err(DecodeErrors::Format("a scan before the frame"));
        }
        if b.is_empty() {
            return Err(DecodeErrors::ExhaustedData);
        }
        let ns = b[0] as usize;
        if ns == 0 || ns > 4 || b.len() != 4 + 2 * ns {
            return Err(DecodeErrors::Format("bad start of scan length"));
        }
        let ss = b[1 + 2 * ns] as usize;
        let se = b[2 + 2 * ns] as usize;
        let ah = (b[3 + 2 * ns] >> 4) as usize;
        let al = (b[3 + 2 * ns] & 15) as usize;
        if se > 63 || al > 13 || ss > 63 || ah > 13 {
            return Err(DecodeErrors::Format("bad spectral selection or successive approximation"));
        }
        let mut order: Vec<usize> = Vec::new();
        let mut i = 0;
        while i < ns {
            let id = b[1 + 2 * i];
            let tables = b[2 + 2 * i];
            let mut k = 0;
            let mut found = self.components.len();
            while k < self.components.len() {
                if self.components[k].id == id {
                    found = k;
                }
                k += 1;
            }
            if found == self.components.len() {
                return Err(DecodeErrors::Format("a scan names an unknown component"));
            }
            let dc = (tables >> 4) as usize;
            let ac = (tables & 15) as usize;
            let (need_dc, need_ac) = if !self.progressive {
                (true, true)
            } else {
                (ss == 0 && ah == 0, ss > 0)
            };
            let dc = if self.progressive && ns == 1 { dc % 4 } else { dc };
            if dc > 3 || ac > 3 || (need_dc && self.dc_tables[dc].is_none()) || (need_ac && self.ac_tables[ac].is_none()) {
                return Err(DecodeErrors::HuffmanDecode("a scan uses a Huffman table that isn't defined"));
            }
            if !self.qt_set[self.components[found].tq] {
                return Err(DecodeErrors::Format("a component uses a quantization table that isn't defined"));
            }
            self.components[found].dc = dc;
            self.components[found].ac = ac;
            self.components[found].q = self.qt[self.components[found].tq];
            self.components[found].pred = 0;
            order.push(found);
            i += 1;
        }
        if self.progressive {
            if ns > self.components.len() {
                return Err(DecodeErrors::Format("more components in a scan than in the frame"));
            }
            if (ns == 1 && se != 0 && ss == 0) || (ns > 1 && se != 0) {
                return Err(DecodeErrors::Format("Can't merge DC and AC corrupt jpeg"));
            }
        }
        let mut r = BitReader::new(self.data, start);
        let (units_x, units_y) = if ns == 1 {
            let c = &self.components[order[0]];
            let w = (self.width * c.h + self.h_max - 1) / self.h_max;
            let h = (self.height * c.v + self.v_max - 1) / self.v_max;
            ((w + 7) / 8, (h + 7) / 8)
        } else {
            (self.mcu_x, self.mcu_y)
        };
        let p = Progression { ss, se, ah, al };
        let total = units_x * units_y;
        let mut todo = self.restart;
        self.eobrun = 0;
        let mut failed = false;
        let mut good_row = 0;
        let rows_per = if ns == 1 && self.components.len() > 1 { self.components[order[0]].v } else { 1 };
        let mut u = 0;
        while u < total {
            if u % units_x == 0 && r.has_data() {
                good_row = (u / units_x) / rows_per;
            }
            if self.restart != 0 {
                if todo == 0 {
                    r.restart();
                    let mut k = 0;
                    while k < self.components.len() {
                        self.components[k].pred = 0;
                        k += 1;
                    }
                    self.eobrun = 0;
                    todo = self.restart;
                }
                todo -= 1;
            }
            let ux = u % units_x;
            let uy = u / units_x;
            if self.progressive && !r.has_data() && (r.past_end > 0 || (ns == 1 && ss == 0 && ah == 0)) {
                // Data that ends early ends the scan, and a scan of the first DC bits of one component also stops at
                // a marker, as in `zune-jpeg`; the coefficients after that point are left alone.
                if r.past_end > 0 {
                    failed = true;
                }
                break;
            }
            if !self.progressive && r.insufficient {
                // As `zune-jpeg` does once the data of a restart interval has run short, the blocks up to the next
                // restart are left with no coefficients.
                u += 1;
                continue;
            }
            if ns == 1 {
                if !self.unit(&mut r, order[0], uy, ux, &p) {
                    failed = true;
                    break;
                }
            } else {
                let mut j = 0;
                while j < order.len() {
                    let ci = order[j];
                    let (h, v) = (self.components[ci].h, self.components[ci].v);
                    let mut y = 0;
                    while y < v {
                        let mut x = 0;
                        while x < h {
                            if !self.unit(&mut r, ci, uy * v + y, ux * h + x, &p) {
                                failed = true;
                            }
                            x += 1;
                        }
                        y += 1;
                    }
                    j += 1;
                }
                if failed {
                    break;
                }
            }
            u += 1;
        }
        if self.progressive {
            // The precision of each coefficient of the band, for the smoothing of blocks that are left incomplete.
            let mut first = true;
            let mut c = 0;
            while c < self.components.len() {
                let mut k = 0;
                while k < 64 {
                    if self.components[c].bits[k] != -1 {
                        first = false;
                    }
                    k += 1;
                }
                c += 1;
            }
            self.first_scan = first;
            self.last_good_row = good_row;
            let mut j = 0;
            while j < order.len() {
                let ci = order[j];
                let mut k = 0;
                while k < 10 {
                    self.components[ci].prev_bits[k] = if first { 0 } else { self.components[ci].bits[k] };
                    k += 1;
                }
                let mut k = ss;
                while k <= se {
                    self.components[ci].bits[k] = al as i8;
                    k += 1;
                }
                j += 1;
            }
            if failed || r.past_end > 0 {
                self.stopped = true;
            }
        }
        Ok(r.pos)
    }

    /// Decodes one block of a scan; false when its data is broken, which ends a progressive image.
    fn unit(&mut self, r: &mut BitReader, ci: usize, by: usize, bx: usize, p: &Progression) -> bool {
        if !self.progressive {
            self.block(r, ci, by, bx);
            return true;
        }
        let base = by * self.components[ci].bw + bx;
        if base >= self.components[ci].coeffs16.len() {
            return true;
        }
        if p.ss == 0 {
            if p.ah == 0 {
                let t = match &self.dc_tables[self.components[ci].dc] {
                    Some(t) => t,
                    None => return false,
                };
                let s = t.decode_baseline(r) as u32;
                let diff = if s == 0 || s > 16 { 0 } else { jpeg_math::extend(r.get_bits(s) as u16, s as u8) };
                let (pred, coef) = jpeg_math::dc_first(self.components[ci].pred, diff, p.al as u8);
                self.components[ci].pred = pred;
                self.components[ci].coeffs16[base][0] = coef;
            } else {
                let bit = r.get_bits(1);
                let c = self.components[ci].coeffs16[base][0];
                self.components[ci].coeffs16[base][0] = jpeg_math::dc_refine(c, bit, p.al as u8);
            }
            return true;
        }
        let mut block = self.components[ci].coeffs16[base];
        let ok = if p.ah == 0 { self.ac_first(r, ci, &mut block, p) } else { self.ac_refine(r, ci, &mut block, p) };
        self.components[ci].coeffs16[base] = block;
        ok
    }

    /// The first scan of a band of AC coefficients in one block (G.1.2.2).
    fn ac_first(&mut self, r: &mut BitReader, ci: usize, block: &mut [i16; 64], p: &Progression) -> bool {
        if self.eobrun > 0 {
            self.eobrun -= 1;
            return true;
        }
        let t = match &self.ac_tables[self.components[ci].ac] {
            Some(t) => t,
            None => return false,
        };
        let mut symbols: Vec<u8> = Vec::new();
        let mut values: Vec<u16> = Vec::new();
        let mut k = p.ss;
        loop {
            let rs = match t.decode(r) {
                Some(rs) => rs,
                None => return false,
            };
            let run = (rs >> 4) as usize;
            let size = (rs & 15) as u32;
            if size != 0 {
                symbols.push(rs);
                values.push(r.get_bits(size) as u16);
                k += run + 1;
            } else if run == 15 {
                symbols.push(rs);
                values.push(0);
                k += 16;
            } else {
                self.eobrun = (1usize << run) + r.get_bits(run as u32) as usize - 1;
                break;
            }
            if k > p.se {
                break;
            }
        }
        let mut wide = [0i32; 64];
        let mut i = 0;
        while i < 64 {
            wide[i] = block[i] as i32;
            i += 1;
        }
        jpeg_math::ac_first(&mut wide, p.ss, p.se, p.al as u8, &symbols, &values);
        let mut i = 0;
        while i < 64 {
            block[i] = wide[i] as i16;
            i += 1;
        }
        true
    }

    /// A refinement scan of a band of AC coefficients in one block (G.1.2.3).
    fn ac_refine(&mut self, r: &mut BitReader, ci: usize, block: &mut [i16; 64], p: &Progression) -> bool {
        let mask = (1i32 << p.al) as i16;
        let mut k = p.ss;
        if self.eobrun == 0 {
            let t = match &self.ac_tables[self.components[ci].ac] {
                Some(t) => t,
                None => return false,
            };
            loop {
                let rs = match t.decode(r) {
                    Some(rs) => rs,
                    None => return false,
                };
                let run = (rs >> 4) as usize;
                let size = rs & 15;
                let mut value = 0i16;
                if size == 0 {
                    if run != 15 {
                        self.eobrun = (1usize << run) + r.get_bits(run as u32) as usize;
                        break;
                    }
                } else {
                    value = if r.get_bits(1) == 1 { mask } else { mask.wrapping_neg() };
                }
                let n = pass_bits(block, k, p.se, run);
                let bits = read_bits(r, n);
                let (next, _) = jpeg_math::refine(block, k, p.se, run as u8, value, p.al as u8, &bits);
                k = next;
                if k > p.se {
                    break;
                }
            }
        }
        if self.eobrun > 0 {
            let mut n = 0;
            let mut j = k;
            while j <= p.se {
                if block[jpeg_math::zz(j)] != 0 {
                    n += 1;
                }
                j += 1;
            }
            let bits = read_bits(r, n);
            jpeg_math::refine_rest(block, k, p.se, p.al as u8, &bits);
            self.eobrun -= 1;
        }
        true
    }

    /// Decodes the block at row `by` and column `bx` of component `ci` of a sequential scan.
    fn block(&mut self, r: &mut BitReader, ci: usize, by: usize, bx: usize) {
        let c = &self.components[ci];
        let base = by * c.bw + bx;
        let dct = match &self.dc_tables[c.dc] {
            Some(t) => t,
            None => return,
        };
        let act = match &self.ac_tables[c.ac] {
            Some(t) => t,
            None => return,
        };
        let s = dct.decode_baseline(r) as u32;
        let mut diff = 0;
        if s != 0 {
            let v = if s > 16 { 0 } else { r.get_bits(s) };
            diff = jpeg_math::extend(v as u16, s as u8);
        }
        let pred = c.pred.wrapping_add(diff);
        let mut symbols = [0u8; 64];
        let mut values = [0u16; 64];
        let mut n = 0;
        let mut pos = 1;
        while pos < 64 {
            let rs = act.decode_baseline(r);
            let run = (rs >> 4) as usize;
            let size = (rs & 15) as u32;
            symbols[n] = rs;
            if size != 0 {
                values[n] = r.get_bits(size) as u16;
                pos += run + 1;
            } else if run != 15 {
                n += 1;
                break;
            } else {
                pos += 16;
            }
            n += 1;
        }
        let mut block = [0i32; 64];
        jpeg_math::ac_first(&mut block, 1, 63, 0, &symbols[..n], &values[..n]);
        block[0] = pred;
        let c = &mut self.components[ci];
        c.pred = pred;
        if base < c.coeffs.len() {
            c.coeffs[base] = block;
        }
    }

    /// The IDCT of every block, the upsampling and the conversion to the output's colorspace.
    fn finish(&mut self) -> Result<Vec<u8>, DecodeErrors> {
        if self.components.is_empty() {
            return Err(DecodeErrors::Format("no frame"));
        }
        let full_w = self.mcu_x * self.h_max * 8;
        let luma = self.options.out == ColorSpace::Luma;
        let wanted = if luma { 1 } else { self.components.len() };
        let mut planes: Vec<Vec<u16>> = Vec::new();
        let mut k = 0;
        while k < wanted {
            let plane = self.plane(k);
            planes.push(plane);
            k += 1;
        }
        let rgb = self.is_rgb();
        let per = if luma { 1 } else { 3 };
        let mut out: Vec<u8> = vec![0; self.width * self.height * per];
        let mut o = 0;
        let mut y = 0;
        while y < self.height {
            let mut i = y * full_w;
            let end = i + self.width;
            if luma || planes.len() == 1 {
                let p0 = &planes[0];
                while i < end {
                    let l = p0[i] as u8;
                    out[o] = l;
                    if !luma {
                        out[o + 1] = l;
                        out[o + 2] = l;
                    }
                    o += per;
                    i += 1;
                }
            } else {
                let (p0, p1, p2) = (&planes[0], &planes[1], &planes[2]);
                while i < end {
                    let (a, b, c) = (p0[i] as u8, p1[i] as u8, p2[i] as u8);
                    let (cr, cg, cb) = if rgb { (a, b, c) } else { jpeg_math::ycc_to_rgb(a, b, c) };
                    out[o] = cr;
                    out[o + 1] = cg;
                    out[o + 2] = cb;
                    o += 3;
                    i += 1;
                }
            }
            y += 1;
        }
        Ok(out)
    }

    /// The samples of component `k`, upsampled to the full padded size, row after row.
    fn plane(&self, k: usize) -> Vec<u16> {
        let c = &self.components[k];
        let stride = c.bw * 8;
        let rows = c.bh * 8;
        let mut p: Vec<u16> = vec![0; stride * rows];
        let smooth = if self.progressive { self.smoothing() } else { false };
        let mut by = 0;
        while by < c.bh {
            let mut bx = 0;
            while bx < c.bw {
                let base = by * c.bw + bx;
                let samples = if self.progressive {
                    if smooth {
                        let mut v = jpeg_math::dequantize16(&c.coeffs16[base], &c.q);
                        self.smooth(k, bx, by, &mut v);
                        jpeg_math::idct(&mut v)
                    } else {
                        samples16(&c.coeffs16[base], &c.q)
                    }
                } else {
                    samples(&c.coeffs[base], &c.q)
                };
                let mut yy = 0;
                while yy < 8 {
                    let row = &mut p[(by * 8 + yy) * stride + bx * 8..(by * 8 + yy) * stride + bx * 8 + 8];
                    let mut xx = 0;
                    while xx < 8 {
                        row[xx] = samples[yy * 8 + xx] as u16;
                        xx += 1;
                    }
                    yy += 1;
                }
                bx += 1;
            }
            by += 1;
        }
        // Past the visible samples, each row repeats its last one (`jpeg_math::pad_row`), and each row below them
        // repeats the last visible row.
        let vis_w = (self.width * c.h + self.h_max - 1) / self.h_max;
        let vis_h = (self.height * c.v + self.v_max - 1) / self.v_max;
        if vis_w < stride {
            let mut y = 0;
            while y < vis_h && y < rows {
                let row = jpeg_math::pad_row(&p[y * stride..(y + 1) * stride], vis_w, stride);
                let mut x = vis_w;
                while x < stride {
                    p[y * stride + x] = row[x];
                    x += 1;
                }
                y += 1;
            }
        }
        let mut y = vis_h;
        while y < rows {
            let mut x = 0;
            while x < stride {
                p[y * stride + x] = p[(vis_h - 1) * stride + x];
                x += 1;
            }
            y += 1;
        }
        let hs = self.h_max / c.h;
        let vs = self.v_max / c.v;
        if hs == 1 && vs == 1 {
            return p;
        }
        let out_w = stride * hs;
        let mut out: Vec<u16> = vec![0; out_w * rows * vs];
        let mut o = 0;
        let fancy = (hs == 2 && vs == 1 && vis_w > 2) || (hs == 1 && vs == 2) || (hs == 2 && vs == 2 && vis_w > 2);
        let mut y = 0;
        while y < rows {
            let cur = &p[y * stride..(y + 1) * stride];
            if !fancy {
                let mut j = 0;
                while j < vs {
                    let mut x = 0;
                    while x < out_w {
                        out[o] = cur[x / hs];
                        o += 1;
                        x += 1;
                    }
                    j += 1;
                }
            } else if vs == 1 {
                o = put_all(&mut out, o, &jpeg_math::widen(cur, 2, 1, 2));
            } else {
                let up_row = if y == 0 { 0 } else { y - 1 };
                let down_row = if y + 1 >= rows { y } else { y + 1 };
                let up = &p[up_row * stride..(up_row + 1) * stride];
                let down = &p[down_row * stride..(down_row + 1) * stride];
                if hs == 1 {
                    o = put_all(&mut out, o, &jpeg_math::blend(cur, up, 1, 2));
                    o = put_all(&mut out, o, &jpeg_math::blend(cur, down, 2, 2));
                } else {
                    let top = narrow(&jpeg_math::blend(cur, up, 0, 0));
                    let bottom = narrow(&jpeg_math::blend(cur, down, 0, 0));
                    o = put_all(&mut out, o, &jpeg_math::widen(&top, 4, 8, 7));
                    o = put_all(&mut out, o, &jpeg_math::widen(&bottom, 4, 8, 7));
                }
            }
            y += 1;
        }
        out
    }

    /// Whether the blocks of a progressive image are smoothed, as `zune-jpeg` and libjpeg do for coefficients that
    /// no scan has made exact: every component has its DC coefficients, every quantizer the smoothing uses is
    /// nonzero, and some component has one of the first nine AC coefficients missing or not yet exact.
    fn smoothing(&self) -> bool {
        let mut all = true;
        let mut some = false;
        let mut k = 0;
        while k < self.components.len() {
            let c = &self.components[k];
            if c.bits[0] < 0 {
                all = false;
            }
            let mut i = 0;
            while i < 10 {
                if c.q[SMOOTHING[i]] == 0 {
                    all = false;
                }
                if i > 0 && c.bits[i] != 0 {
                    some = true;
                }
                i += 1;
            }
            k += 1;
        }
        all && some
    }

    /// libjpeg's smoothing of a progressive block (`decompress_smooth_data` in jdcoefct.c, as `zune-jpeg` 0.5
    /// ports it): coefficients that are still 0 and not exact are estimated from the DC coefficients of the 5 × 5
    /// blocks around, and so is the DC coefficient when no AC one has come. `v` holds the dequantized block.
    fn smooth(&self, k: usize, x: usize, y: usize, v: &mut [i32; 64]) {
        let c = &self.components[k];
        let width = (self.width * c.h + self.h_max * 8 - 1) / (self.h_max * 8);
        let height = (self.height * c.v + self.v_max * 8 - 1) / (self.v_max * 8);
        if x >= width || y >= height {
            return;
        }
        let row_v = if self.components.len() == 1 { 1 } else { c.v };
        let bits = if y / row_v > self.last_good_row {
            if self.first_scan { [-1i8; 10] } else { c.prev_bits }
        } else {
            let mut b = [0i8; 10];
            let mut i = 0;
            while i < 10 {
                b[i] = c.bits[i];
                i += 1;
            }
            b
        };
        let mut change_dc = true;
        let mut i = 1;
        while i < 10 {
            if bits[i] != -1 {
                change_dc = false;
            }
            i += 1;
        }
        let mut exact = true;
        let mut i = 1;
        while i < 6 {
            if bits[i] != 0 {
                exact = false;
            }
            i += 1;
        }
        if !change_dc && exact {
            return;
        }
        // The blocks of an image of one component go row by row, whatever its sampling factors say.
        let one = self.components.len() == 1;
        let vs = if one { 1 } else { c.v };
        let imcu_rows = if one { (self.height + 7) / 8 } else { self.mcu_y };
        let imcu_row = y / vs;
        let block_rows = if vs < height - imcu_row * vs { vs } else { height - imcu_row * vs };
        let image_row = imcu_row * block_rows + y % vs;
        let image_rows = block_rows * imcu_rows;
        let previous = if image_row > 0 { y - 1 } else { y };
        let previous_previous = if image_row > 1 { y - 2 } else { previous };
        let next = if image_row + 1 < image_rows { y + 1 } else { y };
        let next_next = if image_row + 2 < image_rows { y + 2 } else { next };
        let rows = [previous_previous, previous, y, next, next_next];
        let columns = [
            if x >= 2 { x - 2 } else { 0 },
            if x >= 1 { x - 1 } else { 0 },
            x,
            if x + 1 < width - 1 { x + 1 } else { width - 1 },
            if x + 2 < width - 1 { x + 2 } else { width - 1 },
        ];
        let mut dc = [0i32; 25];
        let mut ri = 0;
        while ri < 5 {
            let mut ci = 0;
            while ci < 5 {
                let at = rows[ri] * c.bw + columns[ci];
                dc[ri * 5 + ci] = if at < c.coeffs16.len() { c.coeffs16[at][0] as i32 } else { 0 };
                ci += 1;
            }
            ri += 1;
        }
        let estimates = if change_dc {
            [
                -2 * dc[0] - 6 * dc[1] - 8 * dc[2] - 6 * dc[3] - 2 * dc[4] - 6 * dc[5]
                    + 6 * dc[6]
                    + 42 * dc[7]
                    + 6 * dc[8]
                    - 6 * dc[9]
                    - 8 * dc[10]
                    + 42 * dc[11]
                    + 152 * dc[12]
                    + 42 * dc[13]
                    - 8 * dc[14]
                    - 6 * dc[15]
                    + 6 * dc[16]
                    + 42 * dc[17]
                    + 6 * dc[18]
                    - 6 * dc[19]
                    - 2 * dc[20]
                    - 6 * dc[21]
                    - 8 * dc[22]
                    - 6 * dc[23]
                    - 2 * dc[24],
                -dc[0] - dc[1] + dc[3] + dc[4] - 3 * dc[5] + 13 * dc[6] - 13 * dc[8] + 3 * dc[9] - 3 * dc[10]
                    + 38 * dc[11]
                    - 38 * dc[13]
                    + 3 * dc[14]
                    - 3 * dc[15]
                    + 13 * dc[16]
                    - 13 * dc[18]
                    + 3 * dc[19]
                    - dc[20]
                    - dc[21]
                    + dc[23]
                    + dc[24],
                -dc[0] - 3 * dc[1] - 3 * dc[2] - 3 * dc[3] - dc[4] - dc[5]
                    + 13 * dc[6]
                    + 38 * dc[7]
                    + 13 * dc[8]
                    - dc[9]
                    + dc[15]
                    - 13 * dc[16]
                    - 38 * dc[17]
                    - 13 * dc[18]
                    + dc[19]
                    + dc[20]
                    + 3 * dc[21]
                    + 3 * dc[22]
                    + 3 * dc[23]
                    + dc[24],
                dc[2] + 2 * dc[6] + 7 * dc[7] + 2 * dc[8] - 5 * dc[11] - 14 * dc[12] - 5 * dc[13]
                    + 2 * dc[16]
                    + 7 * dc[17]
                    + 2 * dc[18]
                    + dc[22],
                -dc[0] + dc[4] + 9 * dc[6] - 9 * dc[8] - 9 * dc[16] + 9 * dc[18] + dc[20] - dc[24],
                2 * dc[6] - 5 * dc[7] + 2 * dc[8] + dc[10] + 7 * dc[11] - 14 * dc[12]
                    + 7 * dc[13]
                    + dc[14]
                    + 2 * dc[16]
                    - 5 * dc[17]
                    + 2 * dc[18],
                dc[6] - dc[8] + 2 * dc[11] - 2 * dc[13] + dc[16] - dc[18],
                dc[6] - 3 * dc[7] + dc[8] - dc[16] + 3 * dc[17] - dc[18],
                dc[6] - dc[8] - 3 * dc[11] + 3 * dc[13] + dc[16] - dc[18],
                dc[6] + 2 * dc[7] + dc[8] - dc[16] - 2 * dc[17] - dc[18]
            ]
        } else {
            [
                0,
                -7 * dc[10] + 50 * dc[11] - 50 * dc[13] + 7 * dc[14],
                -7 * dc[2] + 50 * dc[7] - 50 * dc[17] + 7 * dc[22],
                -dc[2] + 13 * dc[7] - 24 * dc[12] + 13 * dc[17] - dc[22],
                dc[9] + dc[15] - 10 * dc[16] + 10 * dc[18] - dc[1] - dc[19] + dc[21] - dc[23] + dc[3] - dc[5]
                    + 10 * dc[6]
                    - 10 * dc[8],
                -dc[10] + 13 * dc[11] - 24 * dc[12] + 13 * dc[13] - dc[14],
                0,
                0,
                0,
                0
            ]
        };
        let mut index = 0;
        while index < 10 {
            let position = SMOOTHING[index];
            let skip = if index == 0 {
                !change_dc
            } else {
                bits[index] == 0 || v[position] != 0 || (!change_dc && index > 5)
            };
            if !skip {
                let quantization = c.q[position] as i64;
                let numerator = c.q[0] as i64 * estimates[index] as i64;
                let magnitude = if numerator < 0 { -numerator } else { numerator };
                let mut prediction = (magnitude + (quantization << 7)) / (quantization << 8);
                if index != 0 && bits[index] > 0 {
                    let most = (1i64 << bits[index]) - 1;
                    if prediction > most {
                        prediction = most;
                    }
                }
                if numerator < 0 {
                    prediction = -prediction;
                }
                v[position] = (prediction as i16) as i32 * c.q[position];
            }
            index += 1;
        }
    }

}

/// Writes `v` into `out` from `o` on, as far as it goes, and gives the position after it.
fn put_all(out: &mut [u16], o: usize, v: &[u32]) -> usize {
    let mut i = 0;
    while i < v.len() && o + i < out.len() {
        out[o + i] = v[i] as u16;
        i += 1;
    }
    o + v.len()
}

fn narrow(v: &[u32]) -> Vec<u16> {
    let mut out: Vec<u16> = vec![0; v.len()];
    let mut i = 0;
    while i < v.len() {
        out[i] = v[i] as u16;
        i += 1;
    }
    out
}

/// The number of correction bits that the pass of G.1.2.3 from zigzag position k takes: one for each nonzero
/// coefficient before the zero after `run` zeros, up to `end`.
fn pass_bits(block: &[i16; 64], k: usize, end: usize, run: usize) -> usize {
    if k > end || end > 63 {
        return 0;
    }
    let mut n = 0;
    let mut r = run;
    let mut k = k;
    loop {
        if block[jpeg_math::zz(k)] != 0 {
            n += 1;
            if k == end {
                break;
            }
        } else {
            if r == 0 || k == end {
                break;
            }
            r -= 1;
        }
        k += 1;
    }
    n
}

/// The next `n` bits, one to an entry.
fn read_bits(r: &mut BitReader, n: usize) -> Vec<u8> {
    let mut bits: Vec<u8> = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        bits.push(r.get_bits(1) as u8);
        i += 1;
    }
    bits
}
