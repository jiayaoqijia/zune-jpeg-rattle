# Third-party sources

What is new here is under the [GNU General Public License, version 3](LICENSE). This page lists what comes from
elsewhere, and whose terms still hold for it.

## The Rust crate `zune-jpeg`

Copyright the zune-image developers, under the [MIT](licenses/zune-jpeg/LICENSE-MIT), the
[Apache 2.0](licenses/zune-jpeg/LICENSE-APACHE) or the [zlib](licenses/zune-jpeg/LICENSE-ZLIB) license.

| Files | Follow |
|:--|:--|
| `zune_jpeg/src/lib.rs`, `zune_jpeg/src/decoder.rs` | The names of version 0.5.17's `JpegDecoder`, `DecoderOptions`, `ColorSpace`, `decode`, `decode_headers`, `dimensions` and `DecodeErrors`, its checks of the frame, scan and table headers, its padding of each component, its choice of upsampler, its recovery from damage in baseline and progressive scans, and its block smoothing, whose estimate formulas are copied from the crate, which has them from libjpeg |
| `zune_jpeg/src/huffman.rs`, `zune_jpeg/src/bits.rs` | The crate's table of 9-bit lookups and its handling of bits read past a marker. The code is new |
| `jpeg_math` | The crate's scalar integer IDCT, with its 13-bit constants, its rounding and its wrapping 32-bit arithmetic; its fixed-point formulas for fancy upsampling and for YCbCr to RGB |

`tests/oracle` and `bench/rust` depend on the crate, and `cargo` downloads it. They also use the crate
[`jpeg-encoder`](https://github.com/vstroebel/jpeg-encoder) (MIT or Apache 2.0, and the IJG license) to write test
images, and `tests/oracle` the crate [`jpeg-decoder`](https://github.com/image-rs/jpeg-decoder) (MIT or Apache 2.0) as a
second decoder. No copy of any of them is in this repository; the 677 bytes of `example/src/main.rt` are an image that
`jpeg-encoder` wrote. The progressive writer in `tests/oracle/src/progressive.rs` is new, and follows the order in
which libjpeg's `jcphuff.c` writes the bits of a scan, and its standard scan script; no code of libjpeg is copied.

## ITU-T T.81

The markers, the Huffman tables of Annex C, the decoding of coefficients (EXTEND of F.2.2.1) and the zigzag order
follow [ITU-T Recommendation T.81](https://www.w3.org/Graphics/JPEG/itu-t81.pdf). Its zigzag table is in
`jpeg_math/specs/Pixels.antt` and `jpeg_math/src/lib.rt`. No other text of it is copied here.

## Needed to build

[Rattle](https://github.com/anthropics/rattle) and its standard library are under the Apache License 2.0. They aren't
part of this repository, but a program that you build contains parts of them.
