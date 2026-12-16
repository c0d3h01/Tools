# tools-ocr design

Text recognition for the site's OCR tool. The engine is our own; what it
reuses is the trained data: the LSTM language files the site already ships
(`<lang>.traineddata`, the `4.0.0_best_int` variant, served gzip-compressed
as `<lang>.traineddata.gz`). Languages in use: ara, chi_sim, deu, eng, fra,
hin, ita, jpn, kor, mar, nld, por, rus, spa, tur.

The OCR tool renders a PDF page at 300 dpi and needs back the page text, and
for each line its baseline and for each word its text and pixel box, grouped
into blocks and paragraphs. The crate is built around that.

## Parts

1. `model`: reads the file: gzip (via `tools-flate`), the component
   container, the character set, the recoder and the network with its
   weights.
2. `net`: runs the network over one line image.
3. `decode`: turns the network's per-timestep probabilities into characters
   with positions and confidences, then words.
4. `layout`: finds text on the page: greyscale, binarisation, skew,
   connected components, blocks, lines, baselines, paragraphs; cuts and
   normalises line images; maps character positions back to page pixels.
5. `recognize`: ties it together with limits, progress and cancellation.

## What it does not do

- The older (pre-LSTM) classifier and its components are ignored. Files
  without a network component are refused.
- Word lists (DAWG components) are not used: decoding relies on the network
  alone. See `decode` for why.
- Vertical CJK text (columns of characters top to bottom): such lines are
  not recognised as lines. Text rotated by more than 5 degrees, and pages
  turned sideways or upside down, are read as if level.
- Per-line retries: the format's own engine reads a line a second time
  inverted when its confidence is low; here a whole page of light text on
  dark is inverted once, but mixed polarity on one page is not handled.
- Tables, pictures with text inside them, and text along curves get no
  special treatment; their text is grouped by whitespace like any other.
- Layers of type `TensorFlow` (none of the shipped files use them).

## The file format

Everything below is what the reader relies on. All integers are in the
byte order of the machine that wrote the file, which is little-endian for
every published file; the reader also handles byte-swapped files (detected
by an impossible component count) but that path is only tested on the
container. A *string* is a `u32` byte length followed by the bytes, with no
terminator. A *vector* is a `u32` count followed by the elements.

### Container

```text
u32 n                 offset slots; 24 in current files (older files have fewer)
i64 offset[n]         absolute offset of each component, -1 when absent
bytes                 the components, in table order
```

Components are read in table order, one after another; each one's size is
the distance from its offset to the next present offset, the last one runs
to the end of the file. A count over 1000 means the file is byte-swapped.
Slot numbers:

| # | Component | Used |
| --- | --- | --- |
| 0 | language config (text) | kept as text |
| 1-16 | older classifier (character set, templates, word graphs, ...) | no |
| 17 | LSTM network and its settings | yes |
| 18, 19, 20 | punctuation, word and number graphs for the network | no |
| 21 | the network's character set (text) | yes |
| 22 | the network's recoder | yes |
| 23 | version string | kept as text |

### Network component (17)

```text
network                       see below
[character set text]          only if component 21 or 22 is absent
string network spec           e.g. "[1,36,0,1 Ct3,3,16 Mp3,3 Lfys64 Lfx96 Lrx96 Lfx512 O1c1]"
i32 training flags            1 = int mode (int8 weights, quantised activations),
                              64 = characters are recoded into code sequences
i32 training iteration, i32 sample iteration
i32 null char                 the network output used as the CTC blank
f32 adam beta, f32 learning rate, f32 momentum
[recoder]                     only if the character set is inline and flag 64 is set
```

When components 21 and 22 are both present, the character set and the
recoder come from them instead. Without flag 64 the recoder is the identity
(character *i* is code *i*).

### Character set (text)

A line with the number of entries, then one line per entry:
`unichar props [metrics] script other_case direction mirror normed`, fields
separated by whitespace, `props` in hexadecimal (1 alpha, 2 lower, 4 upper,
8 digit, 0x10 punctuation), `metrics` a comma-separated group of 4 or 10
numbers that older files omit. Fields after `props` are read while
present. `NULL` stands for the space. Out-of-range `other_case`/`mirror`
point to the entry itself. Inline in component 17, the text is read line by
line and the binary data continues right after the last line.

### Recoder

A vector of entries, one per character set entry:
`i8 self_normalized, i32 length (1..=9), i32 code[length]`. Characters that
share a code sequence decode to the self-normalized entry (else the first).
The reader builds a trie of code sequences for decoding. The space must be
code 0, as the format's own loader insists.

### Network

Each layer: `i8 type` (0 and then the type name as a string in current
files; older files store the type number), `i8 training state`
(1 = enabled), `i8 needs backprop`, `i32 network flags` (64 = per-layer
learning rates, 128 = Adam), `i32 ni`, `i32 no`, `i32 num weights`,
`string name`, then the layer's own fields:

| Type (name) | Fields | Meaning |
| --- | --- | --- |
| `Input` | `i32 batch, height, width, depth, loss type` | input image shape; ni = height, no = depth |
| `Series` | vector of layers, [learning rates] | each layer feeds the next |
| `Parallel`, `Replicated`, `ParBidiLSTM`, `DepParUDLSTM`, `Par2dLSTM` | same | all take the same input; outputs concatenated in order |
| `RTLReversed`, `TTBReversed`, `XYTranspose` | same, one layer | run the layer on x-reversed / y-reversed / transposed data, undo afterwards |
| `Convolve` | `i32 half_x, half_y` | stacks each (2hx+1)x(2hy+1) neighbourhood, x-major then y, zero outside; no weights |
| `Maxpool` | `i32 x, y` | max over x by y rectangles; sizes divide (rounding down) |
| `Reconfig` | `i32 x, y` | stacks x by y rectangles into depth |
| `Tanh`, `Logistic`, `Relu`, `Linear`, `LinLogistic`, `LinTanh`, `Softmax`, `SoftmaxNoCTC` | weight matrix | fully connected with that activation |
| `LSTM`, `SummLSTM`, `LSTMSoftmax`, `LSTMBinarySoftmax` | `i32 na`, gate matrices, [softmax layer] | see below |

The learning rates (with flag 64) are a vector of `f32`.

An LSTM has `ns` cells (the rows of its first matrix) and gate input size
`na = ni + nf + ns` (1-D) or `ni + nf + 2 ns` (2-D, which also adds a second
forget gate). `nf` is `no` for `LSTMSoftmax` (the softmax output is fed
back), `ceil(log2(no))` for `LSTMBinarySoftmax` (the arg-max fed back in
binary) and 0 otherwise. Gate matrices in file order: cell input, input
gate, forget gate, output gate, [y forget gate]; each is `ns` by `na + 1`.
Softmax LSTMs are followed by their output layer (a fully connected layer
from `ns` to `no`). `SummLSTM` outputs only the last timestep of each row.

### Weight matrix

```text
u8 mode            1 = int8, 4 = Adam, 128 = current layout
int8:  i32 rows, i32 cols, i8 fill, i8 w[rows*cols]; vector of f64 scales (f32 in the older layout)
float: i32 rows, i32 cols, f64 fill, f64 w[rows*cols]  (f32 in the older layout)
       when the layer's training state is 1: the update matrix, and with
       Adam the squared-gradient matrix, in the same form
```

Rows are outputs, columns are inputs plus a last bias column. A stored int8
scale is `max |weight| / 127` for its row, so the real weight is
`w * scale`; the engine keeps `scale / 127` so that, with inputs quantised
as `round(x * 127)`, an output is `(sum(w * x_q) + bias * 127) * scale / 127`.

## Network inference (`net`)

A [`Tensor`] is a `width x height` grid of `depth` features, int8 or float,
stored timestep-major (`t = y * width + x`). A line image becomes a
`W x H x 1` tensor: the line's black and white levels are the 25th
percentile of the middle row's local minima and the 75th percentile of its
local maxima (interpolated as the format's training code does), each pixel
maps to `(p - black) / ((white - black) / 2) - 1`, and in int mode that is
scaled by 128, rounded and clipped to ±127.

Layers, as the format defines them:

- `Convolve` stacks the neighbourhood, x outer and y inner, zeros outside.
- `Maxpool`/`Reconfig` reduce by whole rectangles (`W / x`, `H / y`,
  rounding down; the remainder is dropped).
- Fully connected: `out = act(W x + b)`. In int mode the product is
  `(sum(w_i8 * x_i8) + b_i8 * 127) * scale / 127` in 32-bit integers, and
  every output except a softmax is quantised back to int8 as
  `round(127 x)` clipped to ±127.
- LSTM, per timestep along x (rows restart with zero state): the gate input
  is `[x, softmax feedback, previous output, (row-above output)]`,
  quantised in int mode; cell input `tanh`, gates logistic;
  `c = c * f (+ c_above * f_y when f_y > f, 2-D only) + tanh_in * i`,
  clipped to ±100; `h = tanh(c) * o`. `SummLSTM` keeps only each row's last
  output; softmax LSTMs run their output layer on `h` and feed the result
  (or its arg-max in binary) back.
- `RTLReversed`/`TTBReversed`/`XYTranspose` reverse or transpose the input,
  run the inner layer and undo it on the output; parallel layers concatenate
  their outputs in order.
- tanh and logistic use 4096-entry tables (256 per unit) with linear
  interpolation and saturate past 16, as the format's own engine does;
  softmax clips exponents at -86.

Speed: the inner loop is an int8 dot product with sixteen 32-bit lanes,
which compilers vectorise. On one core of the development machine (x86-64,
baseline SSE2) a network the size of the largest shipped ones
(`Ct3,3,16 Mp3,3 Lfys64 Lfx96 Lrx96 Lfx512 O1c111`) takes about 150 ms for a
1200-pixel-wide line (400 timesteps) with `opt-level = 3`, and about three
times as long at `opt-level = "s"`, which is why the workspace builds this
crate at level 3. 80% of the time is the 512-cell LSTM. A letter-size page
at 300 dpi with 11 pt text (48 lines, 63,000 line image columns at height
36) takes about 80 ms of layout and 270 ms to cut line images; with
`Mp3,3` that is about 21,000 timesteps, so roughly 7 to 9 seconds of
network on one core. WebAssembly will be slower; it has not been measured.

## Decoding (`decode`)

The output is a probability per code per timestep, with the model's null
char as the CTC blank. A prefix beam search (12 hypotheses; at each step it
tries the 8 most likely codes above 1e-4 to start a character, and every
continuation the recoder allows above 1e-4) keeps, for each code sequence,
the total probability of all alignments ending in a blank and ending in its
last code; a repeated code only starts a new symbol after a blank.
Hypotheses live in a tree whose nodes are `(parent, code, recoder trie
state)`, so a code that both ends one character and begins a longer one is
followed both ways. Cost is O(timesteps x beam x tried codes), negligible
next to the network.

The winning sequence is aligned to the frames once more with Viterbi to get
each character's first and last timestep and its peak probability (the
lowest over its codes). Word confidence is `100 + 35 ln p` of the least
certain character, clipped to 0..100, which puts a 0.9 character at 96 and
a 0.5 one at 76.

Words are split at spaces; the two special entries `Joined` and
`|Broken|0|1` never print. The network reads left to right, so right-to-left
text comes out in visual order. A line is right-to-left when it has more
strong right-to-left characters than left-to-right ones. Inside a word with
any right-to-left letter, runs of left-to-right letters and digits keep
their order and everything else is reversed. Words are reordered the same
way: in a right-to-left line, runs of left-to-right words keep their order
and the runs are reversed; in a left-to-right line, runs of right-to-left
words are reversed in place. Brackets are not mirrored: training reversed
the text character by character, so the network already outputs the
logical character. This is a reduced bidi algorithm (no embedding levels).

Word lists (DAWGs) are not used: they would need a graph reader and a second
constraint on the search, and they matter mostly for degraded text.

## Layout (`layout`)

Geometry is in page pixels with y down; boxes exclude their right and
bottom edges.

**Greyscale and ink.** RGB(A) becomes BT.601 luma, alpha composited over
white. A global Otsu threshold first decides polarity: when more than half
the page falls on the dark side it is light text on dark, and the grey page
is inverted (and stays inverted for the line images, so the network always
sees dark text). The page is then binarised with Otsu, or with Sauvola
(`k = 0.2`, window a thirtieth of the shorter side, 15..101 pixels, running
column sums so memory is one row of sums) when the paper level of 64-pixel
tiles (their 90th-percentile grey) spreads by more than 40 grey levels
between the darkest and brightest tenth of tiles.

**Components.** 8-connected ink blobs from runs joined with union-find (a
page with more than 24 million runs is refused as noise). The median height
of letter-sized blobs is the text size `h`. Blobs smaller than `0.15 h`,
taller than `8 h`, page-wide pictures, and rules (long and thin either way)
are dropped. Blobs at least `0.4 h` high are letter bodies; the rest
(dots, commas, accents, hyphens) join a line afterwards.

**Lines.** Bodies sorted by left edge are chained: a body joins the line
whose last four bodies it overlaps vertically by at least half the smaller
height, within a horizontal gap of twice the line's letter height, nearest
centre first. Comparing with the last few letters lets a line drift, so
lines are found before deskewing. Small blobs then join the line whose span
and height band they fall in.

**Skew.** For each line, a straight line is fitted to the bottom centres of
its bodies by least squares, twice dropping points more than `0.12` letter
heights off (descenders); lines spanning more than six letter heights vote
with their slope, and the length-weighted median wins. Skews under 0.03 deg
are taken as zero and over the limit (5 deg) as unknown (zero). With a skew
`a`, everything is redone in the turned frame `u = x cos a + y sin a`
(along the line), `v = -x sin a + y cos a` (across). On rendered test pages
the estimate is within 0.015 deg.

**Baselines.** The median bottom `v` of the line's bodies, from the line's
first to its last `u`, turned back to page coordinates.

**Blocks.** A recursive whitespace cut over the lines: split at vertical
gaps over 0.8 median line heights; otherwise at horizontal gaps wider than
one letter height (columns); otherwise try each gap between lines from the
top and split there if either side then splits into columns (a heading over
two columns). Blocks come out top to bottom, columns left to right. Inside a
block, lines are ordered by height, side-by-side lines left to right.

**Paragraphs.** A new paragraph starts at a line gap above
`max(1.5 x median gap, median gap + 0.4 letter heights)`, at a first-line
indent of more than 1.2 letter heights after an unindented line, and in
justified blocks (70% of lines end flush right) after a line that stops
more than three letter heights short.

**Line images.** The line's box in the turned frame, padded by a tenth of
its height (at least 2 pixels), is sampled bilinearly from the grey page
straight into the model's input height, averaging up to 4x4 samples per
output pixel when shrinking; outside the page is white. Column `x` of the
line image is at `u = u_start + x / scale` along the line, which is how
character positions on the network's timesteps come back to the page.

**Word boxes.** Each decoded word has a span along the line. Every blob of
the line goes to the word whose span it is nearest (within 0.6 letter
heights), and a word's box is the union of its blobs' page boxes, so boxes
hug the ink; a word that got no blob gets its span across the line's
height. `gap_words` gives spans from whitespace alone (gaps over a third of
the letter height), used by tests and as a fallback.

## Recognition (`recognize`)

`recognize(model, image, options, progress)` checks the size limit,
converts to grey, runs the layout and reads every line:

- A line thinner than 6 pixels is skipped (nothing that small is
  readable). Its image is cut at the model's input height and at least
  twice the network's x reduction wide, prepared and run through the
  network, and decoded.
- A line whose image would be wider than 8192 columns is read in pieces
  cut at word gaps (a single longer word is cut anywhere), so the
  network's memory stays bounded whatever the page.
- Timestep `t` covers line image columns `t * x_scale .. (t + 1) * x_scale`;
  a word's span of timesteps becomes a span along the line in page pixels.
  Each word then claims the stretch of line up to halfway to its
  neighbours, every ink blob of the line goes to the word whose stretch
  holds it, and the word's box is the union of its blobs' boxes: boxes
  follow the ink, not the network's rough timing.
- Text: words joined by spaces, each line ending in a newline, a blank line
  between paragraphs and between blocks. Confidences of lines, paragraphs,
  blocks and the page are the mean of their words'.

`progress` gets 0 before any work, a fraction before each line (layout
counts as the first 5%) and 1 at the end; returning `false` at any call
returns `Error::Cancelled` straight away. The longest stretch without a
call is one line (a fraction of a second).

## Limits on hostile input

Every count and size is checked before allocating: at most 1000 container
slots, 2^20 character set entries, code sequences of 1..=9 codes below
2^20, matrices of at most 65535 x 65535 and 2^28 weights in all, 256 layers
per list, nesting 64 deep, feature counts up to 65535, windows up to 64, a
decompressed file of at most 512 MiB. Images: at most `max_pixels`
(default 50 million, an A3 page at 300 dpi is 17.4 million) checked before
anything is allocated, buffers must match width x height x format, at most
24 million runs of ink, line images at most 8192 columns. Layer sizes must fit together (a
series' outputs match the next layer's inputs, LSTM gate sizes add up, the
softmax of an LSTM takes its cells), so the forward pass can index without
checks failing. Every failure is an `Error`, never a panic; tests feed every
truncation and thousands of corruptions of a synthetic file.

## Test plan

No real language file can be downloaded on the development machine, so the
reader is tested against a test-only writer (`src/model/writer.rs`) that
produces synthetic files in the documented layout: round trips of int8 and
float networks shaped like the real ones (convolution, pooling, a summarising
LSTM over y, forward and reversed LSTMs, softmax), inline and separate
character sets and recoders, gzip, the older weight layout, training data,
numbered layer types and learning rates, a big-endian container, and
malformed input.

The forward pass is checked against plainly written reference arithmetic
in the tests (exact `tanh`/logistic in f64): a softmax layer by hand, an
int8 tanh layer, float and int8 LSTMs, a summarising LSTM over y, reversed
and bidirectional LSTMs, a 2-D LSTM, softmax-feedback LSTMs (full and
binary), convolution, pooling and stacking by hand, the input levels, and a
whole synthetic model in int and float form agreeing within 0.05. An
ignored test times a network of the shipped size.

The decoder is tested on hand-made probability sequences: blanks and
repeats, a case where the sum over alignments beats the best single path,
multi-code characters (including a code that is both a whole character and
a prefix, and a doubled code that needs a blank between), positions and
confidences, and right-to-left lines with left-to-right words and digits.

Layout is tested on boxes drawn into a grey image (unit tests) and on pages
rendered with the workspace font and raster crates (DejaVu Sans subset from
`crates/font/tests/data`): one column, two columns under a heading, skews
from -4.5 to 3 deg, uneven lighting with noise, paragraphs by indent and
spacing, and white text on black. Every found line is matched to the drawn
one: baseline within 1 pixel (2 when skewed or noisy) and a word box per
drawn word within 2 to 3 pixels of the drawn ink.

Recognition is tested with a hand-made model that reads every dark stroke
as "a" (the line image's columns are summed by a fully connected softmax):
text, word boxes, baselines, progress calls, cancellation at every call,
the size limit, very long lines read in pieces, and 120 random images
(noise, flat, stripes, blotches, every pixel format, sizes down to zero)
through that model and two synthetic LSTM models, which must give results
and never panic.

Real language files are only used by ignored tests, which read a folder
named by `TOOLS_OCR_TESSDATA`: every `*.traineddata(.gz)` in it must load,
and a rendered English paragraph (12 pt at 300 dpi) must come back with a
character error rate under 3% and word boxes within 4 pixels of the ink:

```text
TOOLS_OCR_TESSDATA=/path/to/folder cargo test -p tools-ocr --release --test real_model -- --ignored --nocapture
```

These have not been run yet: no language file could be downloaded while
writing the crate.
