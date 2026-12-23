# What the proofs show

Rattle checks a proof about each program that it builds. This page says what the proofs here claim, what they rest on
and what they leave open. Rattle's own [threat
model](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md)
has the details.

## What is proved

**Every function that decides a pixel is exact.** Each function of [`jpeg_math`](jpeg_math/src/lib.rt) is
`#[total]`: it ends and never panics, and its contract is proved for every input.

- The IDCT, `idct`, gives the samples of `zune-jpeg`'s scalar integer IDCT: a column pass and a row pass in 32-bit
  wrapping arithmetic with its 13-bit constants and rounding, clamped to 0 to 255, and 64 copies of one value for a
  block whose AC coefficients are all 0.
- The decoder runs `idct_fast`, which does each pass of the same IDCT on eight columns or rows at once, in vectors
  of `Simd<i32, 8>`. Its contract is `idct` of the spec, so it gives the same samples for every block. The proof writes
  the 64 coefficients as 64 unknowns; both sides then compute to the same 64 terms once each lane operation of the
  vectors is shown to be the wrapping operation of the spec.
- Huffman decoding: `canonical` gives the canonical codes of Annex C and refuses exactly the tables of more than 16
  lengths or whose codes of some length overflow. `lookup_table` and `decode` give, for any 16 bits, the symbol and
  length of the one code of the table that they start with, as F.2.2.3 decodes it, or 0 when none does.
- The bytes of a scan: `segment_byte` skips the zero stuffed after 0xFF and the fill bytes, and stops at a marker.
- Coefficients: `extend` is EXTEND of F.2.2.1. `ac_first` skips each run of zeros and puts each value at its zigzag
  place, with ZRL and the end of band, and `zz` is the zigzag order of Figure A.6. `dequantize` and `dequantize16`
  multiply each coefficient by its quantizer as the crate does, wrapping.
- Progressive scans (G.1.2): `dc_first` and `dc_refine` give the DC coefficient of a first and a refinement scan,
  shifted by `al`. `ac_first` with `al` reads a first AC scan. `corrected`, `run_pass`, `refine` and `refine_rest` read a
  refinement scan: one correction bit for each coefficient already nonzero, and the new coefficient on the zero after
  the run.
- Rows: `pad_row` repeats the last visible sample into the padding. `widen` and `blend` give `zune-jpeg`'s fancy
  upsampling, and `ycc_to_rgb` its 16- and 15-bit fixed-point conversion to RGB. The specs write the shifts of negative
  numbers with an offset that keeps every step a natural number; that this equals the crate's formula for all 2^24
  inputs was checked by a program, not proved.
- Whole rows: `pad_row8`, `widen2`, `blend2`, `hv_row`, `rgb_row` and `gray_row` give, for a row of bytes, exactly the
  padding, upsampling and color of the functions above, element by element, or leave the output as it was when the
  lengths don't fit. `hv_row` computes sixteen outputs at a time in `Simd<u16, 8>`, and each lane is proved to be the
  spec's value. `four_bytes` reads four bytes of a scan at once, and only when none of them is 0xFF.

**Every program that Bazel builds here has no undefined behaviour, whatever its input.** Those are the ones in
`example`, `tests/vector_test` and `bench`. None reads or writes out of bounds, or uses freed or uninitialised memory.

- The proof covers a program with every crate below it: `zune_jpeg`, `jpeg_math` and Rattle's standard library.
- It reaches down to the x86-64 executable.
- No crate here has `unsafe` code, calls foreign code, sets `proved = False`, lists modules as `unproved` or adds an
  axiom.

A program of yours that uses the library needs its own build, and gets its own proof.

## What is not proved

| Question | What there is instead |
|:--|:--|
| Does the decoder give the pixels that the file holds? | The parts above are proved. What calls them is Rust in Rattle's dialect with no contract: the markers and their tables, the bit buffer, the order of blocks and scans, the recovery from damage, block smoothing, the choice of upsampler and cropping. 6,000 baseline and progressive streams are compared with `zune-jpeg` 0.5.17, and every undamaged one decodes the same |
| Do the specs say what the crate does? | The IDCT, the upsampling and the color are the crate's formulas written out again; the comparison checks that they agree on every test stream |
| Does the decoder refuse what `zune-jpeg` refuses? | Tested on the same streams, a fifth of which are damaged. On some damaged ones the crate recovers in another way; the [README](README.md#tests) gives the counts |
| Does `zune_jpeg/src` ever panic or loop for ever? | Nothing proves that it doesn't. In the dialect a panic, such as an overflow, aborts the program, and that is safe. None happened in the tests, nor in 781,709 damaged streams of the fuzz test. Every loop in it is bounded by the stream, the image or the limit of 100 scans |
| Is it fast? | [Benchmarks](README.md#benchmarks), and nothing is proved |
| Can a program run out of memory or stack? | Nothing. Either one ends the program, and the theorem allows that |

## What the proofs rest on

- **The definitions** in `jpeg_math/specs`, and ITU-T T.81 and `zune-jpeg` 0.5.17 as they read them.
- **The contracts.** A proof shows that the code does what they say, not that they say what you want.
- **AnTT**, which checks the proofs. It is new.
- **Rattle's front end**, which turns the source into the form that the proofs are about, with the desugaring of the
  Rust dialect that `zune_jpeg/src` is written in. It isn't proved correct, and is known to compile some programs
  wrongly. Such a program still gets its proof, but of something other than what the source says. The tests run a
  program that was proved, so they would show a wrong result.
- **The definitions**: what that form means, the logic, and the contracts of the standard library.
- **The machine model**: an x86-64-v3 processor and Linux, as Rattle describes them.
- **The build**: Rattle's own executable, Bazel and its caches.

## Known problems

- Rattle is a research preview. Its authors list known holes, such as stale proof caches, and expect more.
- The proofs were checked with commit `3237c1496` of Rattle only, and on one kind of machine.

## Check it yourself

The [quickstart](README.md#quickstart) has the steps. Trust Bazel's exit status: `bazel build //...` ends with 0 only
if every proof was accepted. If any axiom was used, Rattle prints it and lists it in `NAME.verdict.axioms`. There
should be none.
