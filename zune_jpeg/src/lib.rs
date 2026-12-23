// Copyright 2026 The zune-jpeg-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only
//! A decoder of JPEG images, with the names of the Rust crate `zune-jpeg` 0.5. It reads sequential and progressive
//! DCT images with Huffman coding and 8-bit samples (SOF0, SOF1 and SOF2), gray or YCbCr, with any sampling factors
//! from 1 to 4 and restart intervals, and gives RGB pixels, as the crate does by default, or Luma. The parts that
//! decide the pixels are proved in `jpeg_math`: the bytes of an entropy-coded segment, Huffman decoding, the
//! coefficients of a block with their runs, signs, zigzag order and quantizers, the steps of successive
//! approximation, the IDCT, the padding of rows, the upsampling of chroma and the conversion to RGB.

mod bits;
mod decoder;
mod huffman;
mod idct;

pub use decoder::JpegDecoder;

/// The colorspace of the pixels that a decoder gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSpace {
    /// Three bytes to a pixel, red, green and blue.
    RGB,
    /// One byte to a pixel, the luma: the Y of a YCbCr image, or the samples of a gray one.
    Luma,
}

/// The options of a decoder: the colorspace of its output, RGB by default.
#[derive(Debug, Clone, Copy)]
pub struct DecoderOptions {
    pub(crate) out: ColorSpace,
}

impl DecoderOptions {
    /// The options that `JpegDecoder::new` uses: RGB output.
    pub fn default() -> DecoderOptions {
        DecoderOptions { out: ColorSpace::RGB }
    }

    /// The same options with output in `colorspace`.
    pub fn jpeg_set_out_colorspace(self, colorspace: ColorSpace) -> DecoderOptions {
        DecoderOptions { out: colorspace }
    }

    /// The colorspace of the output.
    pub fn jpeg_get_out_colorspace(&self) -> ColorSpace {
        self.out
    }
}

/// Why a stream can't be decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeErrors {
    /// The stream breaks the format.
    Format(&'static str),
    /// A Huffman table is missing or broken, or a code isn't in its table.
    HuffmanDecode(&'static str),
    /// The stream uses a part of JPEG that this port doesn't decode, such as progressive or arithmetic coding.
    Unsupported(&'static str),
    /// The stream ended before the image.
    ExhaustedData,
    /// The image is larger than the decoder allows.
    LargeDimensions(usize),
}
