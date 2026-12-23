#!/bin/bash
# Copyright 2026 The zune-jpeg-rattle Authors
# SPDX-License-Identifier: GPL-3.0-only
#
# evidence/planted-bugs.sh GROUP, from the repository's root: plants the bugs of GROUP (1 to 4) in jpeg_math, one
# build each, in a copy of the tree beside it, and prints one line per bug. The four groups can run at once.
# evidence/planted-bugs.tsv holds the result.
G=$1
SRC=$PWD
D=$SRC/../zune-jpeg-rattle-mut$G
rm -rf $D; cp -r $SRC $D; rm -rf $D/bazel-* $D/build $D/tests/oracle/target $D/bench/rust/target*
cd $D
L0=$SRC/build/planted-bugs; mkdir -p $L0
try() { # GROUP NAME OLD NEW
  [ "$1" = "$G" ] || return
  F=jpeg_math/src/lib.rt
  cp "$F" $L0/backup-$G
  python3 - "$F" "$3" "$4" <<'PY' || { echo "$2: NOT PLANTED"; return; }
import sys
f,a,b=sys.argv[1:]; s=open(f).read()
if s.count(a)!=1: print("matches:",s.count(a)); sys.exit(1)
open(f,"w").write(s.replace(a,b))
PY
  L=$L0/$(echo "$2" | tr ' /' '__').log
  if timeout 3000 bazel build --jobs=8 --curses=no --noshow_progress //jpeg_math > $L 2>&1; then echo "$2: ACCEPTED"; else
    n=$(grep -c 'has no field' $L); echo "$2: refused | nofield=$n | $(grep -E '^    goal |does not follow|^error' $L | head -3 | cut -c1-170 | tr '\n' '|')"; fi
  cp $L0/backup-$G "$F"
}
try 1 "column rounds with 1023" "let e = even(v[p], v[p + 16], v[p + 32], v[p + 48], 1024);" "let e = even(v[p], v[p + 16], v[p + 32], v[p + 48], 1023);"
try 1 "odd takes 9632 for 9633" "wrapping_mul(9633)" "wrapping_mul(9632)"
try 1 "row shifts the fifth sample by 17" "out[i + 4] = sample(e.3.wrapping_sub(o.0) >> 18);" "out[i + 4] = sample(e.3.wrapping_sub(o.0) >> 17);"
try 1 "the DC shortcut rounds with 1023" ".wrapping_add(4).wrapping_add(1024) >> 3" ".wrapping_add(4).wrapping_add(1023) >> 3"
try 1 "always an error: idct reads past the block" "let dc = sample(v[0]" "let dc = sample(v[64]"
try 2 "ac_first steps one place short" "                k = k + r + 1;" "                k = k + r;"
try 2 "ac_first skips 15 at a run of 16 zeros" "                    k += 16;" "                    k += 15;"
try 2 "dequantize16 takes the next quantizer" "out[i] = (block[i] as i32).wrapping_mul(q[i]);" "out[i] = (block[i] as i32).wrapping_mul(q[(i + 1) % 64]);"
try 2 "dc_first scales the difference" "(p, wrap16((wrap16(p) as i32) * scale))" "(p, wrap16((wrap16(diff) as i32) * scale))"
try 2 "dc_refine adds on a bit of 0" "    if bit == 1 {
        wrap16(c as i32 + pow2" "    if bit != 1 {
        wrap16(c as i32 + pow2"
try 3 "corrected takes from a positive coefficient" "            wrap16(c as i32 + m)" "            wrap16(c as i32 - m)"
try 3 "run_pass stops one zero early" "            if r == 0 || k == e {" "            if r <= 1 || k == e {"
try 3 "refine puts the value one place on" "block[zz(stop)] = value;" "block[zz(stop + 1)] = value;"
try 3 "refine_rest corrects coefficients of 0 too" "        if c != 0 {
            block[p] = corrected" "        if c != 1 {
            block[p] = corrected"
try 3 "search counts MINCODE without doubling" "m = (m + cnt) * 2;" "m = m + cnt * 2;"
try 4 "lookup_table looks at 8 lengths" "out.push(search(counts, values, p * 128, 9));" "out.push(search(counts, values, p * 128, 8));"
try 4 "decode looks up by 7 bits" "let i = (b / 128) as usize;" "let i = (b / 256) as usize;"
try 4 "segment_byte keeps the stuffed zero" "return (255, k + 1, 256);" "return (255, k, 256);"
try 4 "segment_byte stands on the marker" "(0, k - 1, data[k] as u32)" "(0, k, data[k] as u32)"
try 4 "pad_row repeats the first sample" "let last = get16(row, if visible > 0 { visible - 1 } else { 0 });" "let last = get16(row, 0);"
try 4 "harmless twin: skip_fill tests 0xFF as above 0xFE" "while k < data.len() && data[k] == 0xFF {" "while k < data.len() && data[k] > 0xFE {"
rm -rf $D
