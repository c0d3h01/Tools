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
- Vertical CJK text, and text rotated by more than a few degrees.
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
crate at level 3. 80% of the time is the 512-cell LSTM.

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

## Limits on hostile input

Every count and size is checked before allocating: at most 1000 container
slots, 2^20 character set entries, code sequences of 1..=9 codes below
2^20, matrices of at most 65535 x 65535 and 2^28 weights in all, 256 layers
per list, nesting 64 deep, feature counts up to 65535, windows up to 64, a
decompressed file of at most 512 MiB. Layer sizes must fit together (a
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
