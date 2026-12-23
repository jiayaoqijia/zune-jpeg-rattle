<p align="center">
  <img src="docs/logo.svg" width="112" alt="" />
</p>

<h1 align="center">zune-jpeg-rattle</h1>

<p align="center">
  <strong>Baseline and progressive JPEG images, read with the arithmetic that decides each pixel proved</strong>
  <br />
  The Rust crate <a href="https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg"><code>zune-jpeg</code></a>, rewritten in <a href="https://github.com/anthropics/rattle">Rattle</a>
</p>

<p align="center">
  <a href="#formal-verification"><img src="https://img.shields.io/badge/proofs-machine--checked-brightgreen" alt="proofs: machine-checked" /></a>
  <img src="https://img.shields.io/badge/unsafe-none-brightgreen" alt="unsafe: none" />
  <img src="https://img.shields.io/badge/axioms-none-brightgreen" alt="axioms: none" />
  <a href="#tests"><img src="https://img.shields.io/badge/tested%20against%20zune--jpeg%200.5.17-4712%20of%204712%20valid%20the%20same-blue" alt="tested against zune-jpeg 0.5.17: 4712 of 4712 valid the same" /></a>
  <a href="#security"><img src="https://img.shields.io/badge/status-research%2C%20unaudited-orange" alt="status: research, unaudited" /></a>
</p>

<p align="center">
  <a href="https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56"><img src="https://img.shields.io/badge/Rattle-3237c1496-blue?logo=anthropic&amp;logoColor=white" alt="Rattle: 3237c1496" /></a>
  <a href="https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg"><img src="https://img.shields.io/badge/port%20of-zune--jpeg-dea584?logo=rust&amp;logoColor=white" alt="port of: zune-jpeg" /></a>
  <img src="https://img.shields.io/badge/platform-x86--64%20Linux-555555?logo=linux&amp;logoColor=white" alt="platform: x86-64 Linux" />
  <a href="#use-it-with-an-ai-model"><img src="https://img.shields.io/badge/AI%20skill-included-d97757?logo=claude&amp;logoColor=white" alt="AI skill: included" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-a42e2b?logo=gnu&amp;logoColor=white" alt="license: GPL-3.0" /></a>
</p>

<p align="center">
  <a href="#quickstart">Quickstart</a> &middot;
  <a href="#formal-verification">Formal verification</a> &middot;
  <a href="#what-it-took">What it took</a> &middot;
  <a href="#design">Design</a> &middot;
  <a href="#api">API</a> &middot;
  <a href="#tests">Tests</a> &middot;
  <a href="#benchmarks">Benchmarks</a> &middot;
  <a href="#use-it-with-an-ai-model">AI skill</a> &middot;
  <a href="#faq">FAQ</a>
</p>

---

> [!WARNING]
> **This is a research project, and it isn't ready for production.** Rattle is itself a research preview, and
> nobody has audited this code for security. The interface may change without notice. Use it on inputs that you trust.

> [!IMPORTANT]
> **Proved**, in `jpeg_math`: every function that decides a pixel. That is the IDCT, Huffman decoding against the
> canonical codes, the bytes of a scan with their stuffed zeros, dequantization in zigzag order, the runs and signs of
> coefficients, the DC and AC passes of progressive images, first and refinement, the padding of rows, upsampling and
> the conversion to RGB.
> **Only tested:** the decoder in `zune_jpeg` that calls them: the markers, the bit buffer, the order of blocks and
> scans, recovery from damage, block smoothing and cropping. It is Rust in Rattle's dialect, so it is proved free of
> undefined behaviour. 6,000 baseline and progressive streams are compared with the crate `zune-jpeg` 0.5.17, and all
> 4,712 undamaged ones decode to the same pixels. 781,709 damaged streams gave no panic and no endless loop.
> **Missing:** lossless and arithmetic-coded images, 12-bit samples, CMYK and YCCK, and outputs other than RGB and
> gray. The [whole list](#what-is-missing) is below.
> **Limits:** at most 16384 × 16384 pixels and 100 scans, and it is 1.4 to 3 times slower than the crate. Time and
> memory follow the image's size, not the file's: a 140-byte file can ask for 16384 × 16384 pixels, which take 1.4 s
> and 1 GB, and a 1,130-byte progressive one with 100 empty scans takes 21 s and 1.5 GB (the crate 1.8 s). Check
> `width` and `height` from the header before you decode a file from a stranger. [Growth](#growth) has the table.

JPEG keeps a photograph as 8 × 8 blocks of frequencies, quantized and Huffman coded, with the color often kept at half
the size of the brightness. A progressive file sends those frequencies in several scans, the low ones first and the
bits of each in turn. A decoder reads the coefficients of each block, turns them back into samples, brings the color to
full size and converts every pixel to RGB. This repository does that in [Rattle](https://github.com/anthropics/rattle),
as the Rust crate `zune-jpeg` does. A sign taken the wrong way, a code read with one bit too few, a refinement bit put
on the wrong coefficient or a rounding constant off by one gives a wrong image, and in C a read out of bounds. Here
each of those steps has a contract that is proved, and the code that uses them is proved never to read or write out of
bounds.

```rust
use zune_jpeg::{ColorSpace, DecoderOptions, JpegDecoder};

fn main() {
    let bytes = std::fs::read("photo.jpg").unwrap();
    let mut decoder = JpegDecoder::new(&bytes);
    let pixels = decoder.decode().unwrap(); // RGB, three bytes a pixel
    let (width, height) = decoder.dimensions().unwrap();
    assert!(pixels.len() == width * height * 3);

    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma);
    let gray = JpegDecoder::new_with_options(&bytes, options).decode().unwrap(); // one byte a pixel
    assert!(gray.len() == width * height);
}
```

[`example/src/main.rt`](example/src/main.rt) decodes a small image of its own in color and gray, reads its headers
alone, and proves a contract of its own with a theorem of [`Lemmas`](jpeg_math/specs/Lemmas/Blocks.antt). Every build
checks it, and the quickstart runs it.

| Claim | Status |
|:--|:--|
| The IDCT gives the crate's integer samples, and a block of only DC its one value | **Proved** (`jpeg_math`) |
| Huffman codes are the canonical codes of Annex C, an overflowing table is refused, and a code is read by them | **Proved** (`jpeg_math`) |
| The bytes of a scan skip stuffed zeros and stop at a marker | **Proved** (`jpeg_math`) |
| Coefficients take their runs, signs and quantizers, in zigzag order | **Proved** (`jpeg_math`) |
| Progressive scans: DC and AC, first and refinement, with end-of-band runs | **Proved** (`jpeg_math`) |
| Rows are padded, upsampled and converted with `zune-jpeg`'s formulas | **Proved** (`jpeg_math`) |
| No program built here has undefined behaviour, whatever bytes it reads | **Proved** |
| The decoder gives what `zune-jpeg` 0.5.17 gives | **Tested**: 4,712 of 4,712 undamaged streams the same, and 785 of 1,288 damaged ones |
| No panic and no endless loop | **Tested**: 781,709 damaged streams |
| Speed | **Measured**: see [Benchmarks](#benchmarks) |

## Features

- **Read** baseline, extended sequential and progressive images (SOF0, SOF1, SOF2) with Huffman coding and 8-bit
  samples, up to 16384 × 16384 pixels, in one interleaved scan or one scan for each component.
- **Progressive:** spectral selection and successive approximation, DC and AC, first and refinement scans, with
  end-of-band runs, and the crate's block smoothing of images whose AC scans are missing.
- **Gray and color:** one component, or three of YCbCr, or RGB when an Adobe marker or the component names say so.
- **Output** RGB, as `zune-jpeg` gives by default, or gray (`ColorSpace::Luma`).
- **`decode_headers`** reads the size without decoding.
- **Sampling factors** of 1 to 4 in both directions, with `zune-jpeg`'s fancy upsampling for 2 × 1, 1 × 2 and 2 × 2,
  and repetition for the rest.
- **Restart intervals**, with their markers, and the crate's way of going on after damage.
- No `unsafe`, no axioms.

## Quickstart

You need x86-64 Linux with AVX2, gcc, Python 3, Git, Rust with Cargo, and
[Bazelisk](https://bazel.build/install/bazelisk), installed as `bazel`. Rattle has no package manager and no binary
release, so build its compiler from source first. That takes four to six hours, needs [rustup](https://rustup.rs) and
32 GiB of memory, and has to be done once. Rattle's
[README](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md#building-from-source)
says more.

```
# Rattle, at the commit that this repository is proved with
git clone https://github.com/anthropics/rattle.git
git -C rattle checkout 3237c1496
(cd rattle/antt && rustup target add x86_64-unknown-linux-musl)
(cd rattle/rattle && ./bootstrap.sh)
```

Then get this repository beside it, check every proof, and run the tests. Cargo fetches the crates of the comparison,
at the versions of its lock file:

```bash
git clone https://github.com/jiayaoqijia/zune-jpeg-rattle.git
cd zune-jpeg-rattle
bazel build //...
bazel-bin/example/example

# Write the test streams and what zune-jpeg 0.5.17 reads from them, read them here, then damage them
cargo run --locked --release --manifest-path tests/oracle/Cargo.toml build/fixtures
bazel-bin/tests/vector_test/vector_test build/fixtures
bazel-bin/tests/fuzz/fuzz build/fixtures 1000000
```

The first build also checks the proofs of Rattle's standard library, which took about an hour on 8 cores. This
repository's own proofs take about ten minutes more.

### In your own project

Add this to your `MODULE.bazel`, with the real paths:

```starlark
bazel_dep(name = "rattle")
local_path_override(module_name = "rattle", path = "../rattle/rattle")

bazel_dep(name = "zune_jpeg_rattle")
local_path_override(module_name = "zune_jpeg_rattle", path = "../zune-jpeg-rattle")
```

Then put `"@zune_jpeg_rattle//zune_jpeg"` in a target's `deps`, beside `"@rattle//library/std"`, and
`"@zune_jpeg_rattle//jpeg_math"` if your code calls it.

## Formal verification

`bazel build` checks the proof of every contract, and makes no executable if one fails. `jpeg_math` rests on
definitions in [`jpeg_math/specs/Pixels.antt`](jpeg_math/specs/Pixels.antt), which are plain arithmetic on numbers and
lists. This is how a progressive refinement scan reads one band of a block, from there:

```
-- One symbol of a refinement scan: the pass, when k is at most e, then the new coefficient, if there is one, at the
-- position where it stopped. The result is the block, the position after it, and the bits taken.
refine_step b k e r value al bits =
    let p = cond (leb k e) (pass b k e r al bits 0 64) (b, k, 0) in
    (cond (is_zero value) p.0 (set p.0 (zz p.1) value), p.1 + 1, p.2)
```

and this is how the canonical codes of a Huffman table are built:

```
-- `counts` holds the number of codes of length 1, 2, 3 and so on. `first counts l` is the first code of length l + 1.
run c (suc n) = run c n ++ [ c + n ]
first counts (suc l) = (first counts l + at counts l) * 2

-- The codes of the lengths up to l, one for each symbol in order.
codes counts (suc l) = codes counts l ++ run (first counts l) (at counts l)
```

`decode` in [`jpeg_math/src/lib.rt`](jpeg_math/src/lib.rt) reads a code with a table of 512 entries and a search for
the longer codes, as the crate does, and its contract says that it gives the symbol and the length of the one code of
the table that the 16 bits start with, or 0 when none does. `idct` says that its samples are `rows (columns v)`, the
crate's two passes of 32-bit integer arithmetic with their wrapping and rounding, written out once in the specs.

```mermaid
flowchart LR
    src["<b>jpeg_math/src</b><br/>code with contracts"] --> rattle["<b>rattle</b><br/>the compiler"]
    specs["<b>jpeg_math/specs</b><br/>JPEG arithmetic"] --> rattle
    dec["<b>zune_jpeg/src</b><br/>decoder, Rust dialect"] --> rattle
    rattle --> goals["proof goals"]
    goals --> antt{"<b>AnTT</b><br/>the proof checker"}
    proofs["<b>jpeg_math/proofs</b><br/>answers to the goals"] --> antt
    antt -- "each goal is proved" --> exe["x86-64 executable"]
    antt -- "a goal is open" --> stop["no executable"]
    classDef good fill:#d3f9d8,stroke:#2b8a3e,color:#1b1b1b
    classDef bad fill:#ffe3e3,stroke:#c92a2a,color:#1b1b1b
    class exe good
    class stop bad
```

### What is proved

Every function of [`jpeg_math`](jpeg_math/src/lib.rt) is `#[total]`: it ends, never panics, and gives what its
contract says for every input.

| Part | Functions | Contract |
|:--|:--|:--|
| IDCT | `idct`, `column`, `row`, `even`, `odd`, `sample` | `idct v`: 64 copies of `flat (v 0)` when the AC coefficients are 0, else the crate's column pass then row pass, clamped to 0 to 255 |
| IDCT on eight lanes | `idct_fast`, `pass1`, `pass2`, `even_v`, `odd_v`, `join`, `join8`, `lanes_of`, `ac_zero` | `idct_fast v ≡ idct v`: the same 64 samples, with each pass done on eight columns or rows at once in `Simd<i32, 8>` |
| Huffman | `canonical`, `lookup_table`, `search`, `decode` | the canonical codes exactly when no length overflows; the lookup table and the slow search together give the one code that the bits start with, its symbol and length |
| Bytes of a scan | `segment_byte`, `skip_fill`, `four_bytes` | the next byte, a stuffed zero skipped after 0xFF, fill bytes skipped, and a marker left where it is; four bytes at once when none of them is 0xFF |
| Coefficients | `extend`, `ac_first`, `dequantize`, `dequantize16`, `zz`, `get8`, `get16` | EXTEND of F.2.2.1; each run of zeros skipped and each value put at its zigzag place; each coefficient times its quantizer, wrapping as the crate's |
| Progressive | `dc_first`, `dc_refine`, `corrected`, `run_pass`, `refine`, `refine_rest` | G.1.2.1 and G.1.2.3: the DC difference shifted by `al`; one correction bit for each nonzero coefficient; the new coefficient on the zero after the run |
| Rows | `pad_row`, `widen`, `blend`, `ycc_to_rgb` | the last visible sample repeated to the padded width; `zune-jpeg`'s fancy upsampling; its 16- and 15-bit fixed-point color |
| Whole rows of bytes | `pad_row8`, `widen2`, `blend2`, `hv_row`, `taps`, `hv8`, `rgb_row`, `gray_row` | the same on a row at once: padding, fancy upsampling across, down, and both for 2 × 2 sampling with sixteen outputs at a time in `Simd<u16, 8>`, then RGB or gray; a row whose lengths don't fit is left as it was |

Every program that Bazel builds here, which are the example, the tests and the benchmark, is proved to have no
undefined behaviour, with `zune_jpeg` and every library below it: no read or write out of bounds, and no use of freed or
uninitialised memory. [SOUNDNESS.md](SOUNDNESS.md) says exactly what that covers.

### What is only tested

`zune_jpeg/src` is Rust in Rattle's dialect, with no contracts. A panic there aborts the program; none happened in any
test. It reads the markers and their tables, keeps the bit buffer, picks the table, block and scan that come next,
recovers from damage as the crate does, smooths the blocks of a progressive image whose AC scans are missing, chooses
the upsampler, and crops the padded image. Those are tested only, by the comparison and the damaged streams below.

### For other proofs

[`jpeg_math/specs/Lemmas`](jpeg_math/specs/Lemmas.antt) has theorems about the specs for other projects, such as
`idct-flat`: a block whose AC coefficients are all 0 gives 64 equal samples. The example uses it.

### What the proofs rest on

- **The definitions** in `jpeg_math/specs`, and ITU-T T.81 and `zune-jpeg` as they read them.
- **The contracts.** A proof shows that the code does what they say, not that they say what you want.
- **AnTT**, which checks the proofs, **Rattle's front end** and its Rust dialect, which turn the source into the form
  that the proofs are about, the **machine model** of x86-64 and Linux, and **the build**: Rattle's executable, Bazel
  and its caches. [SOUNDNESS.md](SOUNDNESS.md) has the details.

## What it took

Lines, without comments and blank ones:

| Part | Code | Contracts | Specification | Proofs |
|:--|--:|--:|--:|--:|
| `jpeg_math` | 660 | 96 | 287 | 834 |
| `zune_jpeg`, in Rust's dialect | 1,483 | | | |

Most goals fell to the default tactic once each loop had its invariant: the output so far is the specification's list
up to that index. The rest took about thirty short lemmas, most of which step a recursive definition from `n` to `n + 1`, and a
few answers by hand: that `canonical` may stop at the first length that overflows, that a code found in the table of 9
bits is the one the slow search would find, and that a refinement pass ends where the spec's does. The eight-lane IDCT
and the whole-row functions have their own definitions, in `specs/Vectors.antt`, each lane of which is proved equal
to the scalar spec once (`proofs/Vectors.antt`), so that the contracts stay those of the scalar functions.

## Design

```mermaid
flowchart TD
    m["markers: SOI, APPn, DQT, DHT (canonical, lookup_table), DRI, SOF0/1/2"] --> s["each scan: segment_byte, decode, extend"]
    s --> b["baseline: ac_first; progressive: dc_first, dc_refine, ac_first, refine"]
    b --> c["coefficients of every block, kept until the last scan"]
    c --> i["dequantize, then idct of each block"]
    i --> p["pad_row past the visible samples"]
    p --> u["widen and blend, or repetition"]
    u --> rgb["ycc_to_rgb, or the gray plane, cropped to the image"]
```

The decoder reads the whole stream, as the crate does. It keeps the coefficients of every block of every component
until the last scan, so one interleaved scan, one scan a component and the scans of a progressive image are decoded
alike. Then it turns each block into samples, repeats each component's last visible column and row into its padding,
brings each component to full size and converts every pixel.

## API

| Item | What it does |
|:--|:--|
| `JpegDecoder::new(&bytes)` | A decoder of a stream in memory |
| `JpegDecoder::new_with_options(&bytes, options)` | The same, with `DecoderOptions` |
| `DecoderOptions::default().jpeg_set_out_colorspace(c)` | Choose `ColorSpace::RGB` or `ColorSpace::Luma` |
| `decode()` | The image, row after row, three bytes a pixel or one |
| `decode_headers()` | Read the markers up to the first scan, for `dimensions` |
| `dimensions()` | The width and height, once the headers are read |
| `output_colorspace()` | The color space that `decode` gives |
| `DecodeErrors` | Why a stream can't be decoded: `Format`, `HuffmanDecode`, `Unsupported`, `ExhaustedData`, `LargeDimensions` |

### What is missing

- Lossless (SOF3) and arithmetic-coded images, 12-bit samples, and DNL markers.
- CMYK and YCCK, and images of two or four components.
- Outputs other than RGB and gray (RGBA, YCbCr, BGR), scaled decoding, ICC, EXIF and XMP.
- Proofs of `zune_jpeg/src`.

### How it differs

The API is a small part of that of `zune-jpeg` 0.5.17. `JpegDecoder::new` takes a byte slice where the crate takes a
`ZCursor`, and `DecodeErrors` has fewer variants. On damaged streams the port and the crate agree on most, and on the
rest the crate recovers in another way; the counts are below.

## Use it with an AI model

[`skills/zune-jpeg-rattle`](skills/zune-jpeg-rattle/SKILL.md) is a skill for Claude Code and other tools that read
[Agent Skills](https://agentskills.io). It tells the model how to add the library to a project, what each function
promises, and what a proof can build on. In Claude Code:

```
/plugin marketplace add jiayaoqijia/zune-jpeg-rattle
/plugin install zune-jpeg-rattle@zune-jpeg-rattle
```

Or copy the folder into your tool's folder of skills:

```bash
cp -r skills/zune-jpeg-rattle ~/.claude/skills/
```

Then ask for what you need, for example:

> Read the JPEG thumbnails in this folder and give me the average color of each.

Rattle's own [two skills](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/skills)
help with the language and its proofs, so install them too.

## Layout

```
zune_jpeg/          the decoder, in Rust's dialect
jpeg_math/          the proved parts: src, specs (Pixels, Lemmas), proofs
example/            a small image decoded, and a proof that uses a lemma
tests/oracle/       writes the test streams, and reads them with zune-jpeg 0.5.17
tests/vector_test/  reads them here and compares
tests/fuzz/         damages them a million ways and reads them here
bench/              the benchmark, and bench/rust for the crate
evidence/           the planted bugs
```

## Tests

The [oracle](tests/oracle/src/main.rs) writes 6,000 streams. Half are baseline, from the crate `jpeg-encoder`: gray and
color, at sizes up to 96 × 72 and qualities of 1 to 100, with sampling factors of 1, 2 and 4 in each direction,
restart intervals of 1 to 8, and standard or optimized Huffman tables. Half are progressive: a quarter from
`jpeg-encoder`, and the rest from a [writer of its own](tests/oracle/src/progressive.rs) with random complete Huffman
tables, restart intervals, and the scan scripts of libjpeg or random ones, with spectral selection and successive
approximation of DC and AC. A quarter are decoded to gray. Every fifth stream is damaged: a flipped bit, a cut, or a
random byte. The oracle decodes each with `zune-jpeg` 0.5.17, with its SIMD paths off and on, which gave the same pixels
for every stream, and also with the crate `jpeg-decoder` as a second opinion on which streams are valid. The
[vector test](tests/vector_test/src/main.rs) decodes every stream here and compares the size and the pixels, or that
both refuse, and the size from `decode_headers`. On Linux, from a fresh clone:

```
baseline: 3000 streams (637 damaged, 37 of them only because jpeg-decoder refuses them; 700 to Luma): 2634 decoded as zune-jpeg 0.5.17 decodes them (271 of them damaged), 285 refused by both, 69 with other pixels
  decoded by zune-jpeg only: 9, by the port only: 3
  the same as zune-jpeg with its SIMD paths on: 2634
  the same size from decode_headers: 2991 of 3000
  undamaged streams that differ: 0 of 2363
progressive: 3000 streams (651 damaged, 51 of them only because jpeg-decoder refuses them; 753 to Luma): 2863 decoded as zune-jpeg 0.5.17 decodes them (514 of them damaged), 84 refused by both, 48 with other pixels
  decoded by zune-jpeg only: 2, by the port only: 3
  the same as zune-jpeg with its SIMD paths on: 2863
  the same size from decode_headers: 2997 of 3000
  undamaged streams that differ: 0 of 2349
```

Every one of the 4,712 undamaged streams decodes to the same pixels, and `decode_headers` gives the same size for each.
Of the 1,288 damaged ones, 785 decode the same and 369 are refused by both; in the other 134 the crate recovers from the
damage in another way than the port.

The [fuzz test](tests/fuzz/src/main.rs) takes the same streams and damages each one to eight ways at once: flipped
bits, cuts, bytes set, copied or deleted, markers inserted, and a tenth of random bytes after the start marker. It
decodes each to RGB, to gray and its headers alone. A million rounds gave 781,709 streams, the rest being frames of
more than 4,000,000 pixels that it skips to stay fast, with no panic and no endless loop, in under a minute.

### Planted bugs

42 bugs were planted in `jpeg_math` by [evidence/planted-bugs.sh](evidence/planted-bugs.sh), one build each, with at
least one in every main function: the IDCT's column and row passes and its DC shortcut, its eight-lane passes and their
rounding and clamping, the run and zigzag of AC coefficients, dequantization, the DC and AC passes of progressive
scans, the Huffman search and lookup table, the bytes of a scan four at a time, the padding of rows, upsampling and the
conversion of whole rows to RGB and gray. The build refused 40. 34 of those show an open goal or a proof that fails
over a value; in the other six the change broke a proof by hand, with `has no field`, a type error or a `grind` that
gives up, so they don't count. Two bugs write or read one block past the end, which always fails, and the build refuses
both. The last two are harmless twins, the same code spelled another way, and the build accepted them. Each bug and its
refusal is in [evidence/planted-bugs.tsv](evidence/planted-bugs.tsv), beside 14 earlier ones in `extend`,
`canonical`, `widen`, `blend` and `ycc_to_rgb`.

## Benchmarks

Time to read three 512 × 512 photograph-like images at quality 85, and the lower the better: baseline 4:2:0 from
`jpeg-encoder` (21,211 bytes), progressive 4:2:0 with libjpeg's scan script (42,422 bytes) and baseline gray (14,212
bytes). `Rust` is `zune-jpeg` 0.5.17 with its default settings, compiled by rustc 1.97 with LTO. Rattle always assumes a
processor with AVX2, and the last column lets rustc assume it too.

| Image | This crate | Rust | Rust with AVX2 |
|:--|--:|--:|--:|
| baseline 4:2:0 | 2.37 ms | 0.82 ms | **0.81 ms** |
| baseline 4:2:0, the crate's SIMD paths off | | 1.87 ms | 1.10 ms |
| progressive 4:2:0 | 4.92 ms | 2.54 ms | **2.31 ms** |
| progressive 4:2:0, SIMD off | | 3.69 ms | 2.79 ms |
| gray | 1.05 ms | 0.75 ms | **0.50 ms** |
| gray, SIMD off | | 1.25 ms | 0.65 ms |

These are the best of 30 runs, the three programs taking turns, on a shared cloud machine (Intel Xeon at 2.20 GHz)
that was busy with other builds, so the numbers are rough. All give the same pixels. The port is slower everywhere:
2.9 times the crate on baseline color, 1.9 to 2.1 times on progressive and 1.4 to 2.1 times on gray. Against the
crate's scalar paths it is 1.3 to 2.2 times slower on baseline color. The IDCT runs on eight columns, then eight rows,
at once in `Simd<i32, 8>`, and 2 × 2 upsampling sixteen outputs at once in `Simd<u16, 8>`; both are proved to give
what the scalar specs give. Each block's samples go straight into a plane of bytes, and each output row is upsampled
and converted on its own, in slices sized once. Of the 2.4 ms, reading the scans with their IDCT takes about two
thirds and the upsampling and conversion to RGB the rest. `bazel-bin/bench/bench DIR` and `cargo run --release --
DIR` in `bench/rust` run the two programs; the second writes the images first.

### Growth

The work of a decode grows with the pixels and the scans, and much less with the file. Gray images, one component,
every block zero, on one x86-64 Linux machine; port, then `zune-jpeg` 0.5.17 under Rust 1.97 with LTO:

| File | Bytes | Time | Peak memory |
|:--|--:|--:|--:|
| 2048 × 2048, no restarts | 16,524 | 18.7 / 17.9 ms | 17 / 15 MB |
| the same, a restart every 64 blocks | 18,576 | 19.2 / 18.2 ms | 17 / 15 MB |
| the same, every 8 blocks | 32,912 | 18.9 / 19.3 ms | 17 / 15 MB |
| the same, every block | 196,752 | 19.8 / 23.7 ms | 17 / 15 MB |
| 1024 × 1024 progressive, 2 scans | 4,246 | 6.8 / 7.3 ms | 6 / 7 MB |
| the same, 10 scans | 20,710 | 11.5 / 9.8 ms | 6 / 7 MB |
| the same, 50 scans | 103,030 | 34 / 24 ms | 6 / 7 MB |
| the same, 100 scans | 205,930 | 63 / 42 ms | 7 / 7 MB |
| 1024 × 1024, no scan data | 140 | 4.6 / 2.9 ms | 4 / 5 MB |
| 4096 × 4096, no scan data | 140 | 73 / 45 ms | 66 / 52 MB |
| 16384 × 16384, no scan data | 140 | 1.37 / 0.81 s | 1,049 / 789 MB |
| 1024 × 1024 progressive, 100 scans without data | 1,130 | 86 / 7.5 ms | 6 / 7 MB |
| 4096 × 4096, the same | 1,130 | 1.25 / 0.11 s | 99 / 84 MB |
| 16384 × 16384, the same | 1,130 | 20.6 / 1.8 s | 1,573 / 1,313 MB |

Restarts cost little: one in every block, which makes the file 12 times longer, adds 6 % to the time. Each scan of a
progressive image costs about 0.6 ms a megapixel here and 0.35 ms in the crate. A scan without data is where the port
is slowest, about 11 times slower than the crate; why has not been looked into. The work isn't bounded by the file's
length: a decoder makes the whole image that the header asks for, however little data follows. Check the size in the
header first.

## FAQ

### Is the whole decoder proved?

No. The functions that compute the pixels are proved: the bytes of a scan, Huffman decoding, the coefficients of a
block and their successive approximation, the IDCT, the padding, the upsampling and the color conversion. The code that
calls them, which decides which block, table and scan comes next, is proved free of undefined behaviour and tested. A
stream that makes the decoder return wrong pixels without breaking memory safety is possible in principle, and only the
tests speak against it.

### Is it ready for production?

No. See the warning at the top, and [SECURITY.md](SECURITY.md).

### Can I use it from Rust or C?

Not directly. Rattle builds Rattle programs, and `zune_jpeg/src` is Rust only in Rattle's dialect. A Rust program can
keep using `zune-jpeg`.

### How much memory does it need?

The whole stream, four bytes for every coefficient of the padded image (and two more for a progressive one), its
samples at full size, and the output. There is no limit beyond 16384 × 16384 pixels, the crate's default, and 100 scans.

### Why is there no CI badge?

Checking the proofs needs a large Linux machine, so there is no CI. The quickstart is what a reviewer runs.

## Security

Please report security problems privately, as [SECURITY.md](SECURITY.md) says, and not in a public issue. RustSec lists
no advisory for `zune-jpeg`.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License and credits

GPL-3.0-only, see [LICENSE](LICENSE). The crate `zune-jpeg` is by the zune-image developers, under MIT, Apache 2.0 or
zlib. [THIRD_PARTY.md](THIRD_PARTY.md) lists what this port follows from it, and ITU-T T.81. Rattle is by Anthropic.
