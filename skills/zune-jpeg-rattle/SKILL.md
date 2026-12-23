---
name: zune-jpeg-rattle
description: "Use zune-jpeg-rattle, a baseline and progressive JPEG decoder for Rattle. Use when Rattle code (.rt or .rs files) reads JPEG images, when porting Rust code that uses the `zune-jpeg` crate, or when a proof needs JPEG's IDCT, Huffman decoding, coefficient runs and signs, progressive refinement, chroma upsampling or YCbCr to RGB."
license: GPL-3.0-only
---

# zune-jpeg-rattle

Reads baseline, extended sequential and progressive JPEG images with Huffman coding and 8-bit samples (SOF0, SOF1 and
SOF2), gray or YCbCr, with any sampling factors from 1 to 4 and restart intervals, and gives RGB or gray pixels, with
the names of the Rust crate `zune-jpeg` 0.5. Every function that decides a pixel is proved in the small library
`jpeg_math`: the IDCT, Huffman decoding, the bytes of a scan, the runs, signs and quantizers of coefficients, the DC and
AC passes of progressive scans, the padding of rows, upsampling and the conversion to RGB. The code in `zune_jpeg` that
calls them is Rust in Rattle's dialect: proved free of undefined behaviour, and tested against the crate `zune-jpeg`
0.5.17, but without a contract that says what it reads.

## Set up

Rattle builds on x86-64 Linux only. On another system, work in a Linux machine that has a built checkout of
[Rattle](https://github.com/anthropics/rattle). This library is proved with Rattle's commit `3237c1496`.

1. Look for a checkout of `zune-jpeg-rattle`. If there is none, clone
   `https://github.com/jiayaoqijia/zune-jpeg-rattle.git` beside the project.
2. Add this to the project's `MODULE.bazel`, with the real paths. Every module has to use the same `rattle`.

   ```starlark
   bazel_dep(name = "rattle")
   local_path_override(module_name = "rattle", path = "../rattle/rattle")

   bazel_dep(name = "zune_jpeg_rattle")
   local_path_override(module_name = "zune_jpeg_rattle", path = "../zune-jpeg-rattle")
   ```

3. Add `"@zune_jpeg_rattle//zune_jpeg"` to the `deps` of the target in `BUILD.bazel`, beside `"@rattle//library/std"`.
   Add `"@zune_jpeg_rattle//jpeg_math"` too if your code calls it.

## Call it

[`example/src/main.rt`](../../example/src/main.rt) is a whole program that every build compiles and checks:

```rust
use zune_jpeg::{ColorSpace, DecoderOptions, JpegDecoder};

let mut decoder = JpegDecoder::new(&bytes);
let pixels = decoder.decode()?;                  // RGB, three bytes a pixel, row after row
let (width, height) = decoder.dimensions().unwrap();

let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma);
let gray = JpegDecoder::new_with_options(&bytes, options).decode()?; // one byte a pixel

let mut headers = JpegDecoder::new(&bytes);
headers.decode_headers()?;                       // the size, without decoding
```

- **Baseline, extended sequential and progressive.** Lossless, arithmetic-coded, 12-bit, CMYK, YCCK and DNL images give
  `DecodeErrors::Unsupported`.
- **The output** is RGB or gray (`ColorSpace::Luma`). Asking a decoder of RGB components for gray gives
  `Unsupported`. There is no scaled decoding.
- At most 16384 × 16384 pixels and 100 scans.
- Damaged streams are read on as the crate reads on in most cases, but not in all of them.
- The whole stream is in memory, and every coefficient is kept until the last scan.
- It is 1.4 to 3 times slower than the crate.

## Prove with it

`zune_jpeg`'s own functions have no contracts, so a proof can't build on what they return. `jpeg_math` can be called
directly:

| Function | Contract, in terms of `jpeg_math`'s `specs` |
|:--|:--|
| `jpeg_math::idct(v)` | `idct v.old`: the crate's integer IDCT, or 64 copies of `flat (v 0)` when the AC coefficients are 0 |
| `jpeg_math::idct_fast(v)` | `idct v.now`: the same samples, computed on eight lanes at once; `v` is left as it was |
| `jpeg_math::lookup_table(counts, values)`, `jpeg_math::decode(lookup, counts, values, bits)` | `decode counts values (bits % 65536)`: the symbol and length of the code that the 16 bits start with, or 0 |
| `jpeg_math::canonical(counts)` | `Some (codes …)`, the codes of C.2 for each symbol in order, exactly when there are at most 16 lengths and no length's codes overflow |
| `jpeg_math::segment_byte(data, pos)` | the next byte of a scan, its stuffed zero skipped, and a marker left in place |
| `jpeg_math::extend(v, s)` | `extend v s`: `v` when its top bit is set, `v - (2^s - 1)` otherwise, 0 for no bits or more than 16 |
| `jpeg_math::ac_first`, `dequantize`, `dequantize16` | the AC coefficients of a block from its symbols, in zigzag order; each coefficient times its quantizer |
| `jpeg_math::dc_first`, `dc_refine`, `refine`, `refine_rest` | the DC and AC passes of progressive scans, G.1.2 |
| `jpeg_math::pad_row(row, visible, n)` | the row, its last visible sample repeated to `n` |
| `jpeg_math::widen`, `blend`, `ycc_to_rgb` | `zune-jpeg`'s fancy upsampling and fixed-point color, clamped to 0 to 255 |

Theorems about the specs are in `Rattle.jpeg_math.specs.Lemmas`: `Blocks.idct-flat` says that a block whose AC
coefficients are all 0 gives `replicate 64 (flat (ati v 0))`. Put `idct-flat` in a rule set, as `example/proofs/Lib.antt`
does.

## Check your work

- `bazel run //PACKAGE:NAME.dev` lists open goals in seconds to minutes, but gives no verdict. Only `bazel build` with
  exit status 0 does.
- The first build also checks Rattle's standard library, which takes an hour or more on 8 cores.
- If a goal stays open, strengthen an invariant or add a lemma. Don't weaken a contract, and don't use `unproved`,
  `proved = False` or an axiom, because then the proof says nothing.
- Rattle's own `rattle` and `antt` skills explain contracts, invariants and tactics.

## License

The library is under GPL-3.0. Tell the user if their project isn't under a compatible license, because a program that
contains the library can then not be distributed.
