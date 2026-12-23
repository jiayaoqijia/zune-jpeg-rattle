// Copyright 2026 The zune-jpeg-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only
//! The samples of one block: dequantization and the IDCT, both in `jpeg_math`.

/// The 64 samples of a block of coefficients in natural order, times the quantizers `q`.
pub(crate) fn samples(coefficients: &[i32; 64], q: &[i32; 64]) -> [u8; 64] {
    let mut v = jpeg_math::dequantize(coefficients, q);
    jpeg_math::idct(&mut v)
}

/// The same for the coefficients of a progressive image, kept in i16.
pub(crate) fn samples16(coefficients: &[i16; 64], q: &[i32; 64]) -> [u8; 64] {
    let mut v = jpeg_math::dequantize16(coefficients, q);
    jpeg_math::idct(&mut v)
}
