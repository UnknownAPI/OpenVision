# Code reading

The extension `openvision.codes` (`crates/ov-codes`, ADR 0044) reads
codes with rxing, a pure Rust port of ZXing (Apache-2.0). It is part of
every build (no OpenCV needed) and is loaded by the CLI, the MCP server
and the desktop application.

## `codes.read` — Read Codes

Input: a gray8 image (convert colour images first). Options: Symbology
(`any` or one of the list below), Try Harder (default on), Maximum Codes
(1–256, default 16), Maximum Length (bytes kept of text and raw bytes per
code, default 4096).

Outputs: Codes (`List<codes.code>`), Count, Found. Nothing found is an
empty list and Found false — not an error. Each symbol is reported once
(a symbol found twice by the multiple reader, same symbology and text
with centres within 4 px, is kept once), in reading order: by centre,
top to bottom, then left to right.

`codes.code`:

| Field | Meaning |
| --- | --- |
| `symbology` | `codes.symbology` |
| `text` | the decoded content as text, the decoder's character-set handling, at most Maximum Length bytes (cut at a character boundary) |
| `raw_bytes` | `List<Int>`, 0–255: the data codewords as rxing reports them for 2D symbols (not necessarily the payload bytes); empty for 1D codes |
| `truncated` | the text was cut |
| `points` | `List<std.point2d>` in the image's frame: finder patterns or corners of a 2D symbol, the ends of the scan line of a 1D code |
| `center` | the mean of the points |

Codes draw as their points joined (a quadrilateral, or the scan line)
and their centre.

### Reading a zone

The node reads the image it is given. To read a code where it is expected,
crop that zone first: `std.roi.place` (the zone through a fixture),
`std.roi.properties` (its axis-aligned bounds in the image) and
`std.image.crop`, which keeps the frame mapping, so the code's points and
centre are still in the frame of the full image. Leave the quiet zone in
the crop. The industrial demonstration does this: on its 12 images the
decoded text and codewords are those of the whole image, and the corners
differ by up to 0.11 px, because rxing's binarizer works in blocks that
depend on the image's size. Its corners are a position, not a measurement.

## `codes.gs1_check` — expression function

`codes.gs1_check(text)` is true when `text` is digits whose last is the
GS1 check digit of the others (weights 3 and 1 from the right; EAN-8,
EAN-13, UPC-A, GTIN-14, SSCC) and false for anything else, including an
empty text or one with other characters. Test:
`the_gs1_check_digit_is_verified` (four valid numbers, six invalid
texts). `examples/industrial-inspection` uses it on a Data Matrix's
content.

## Supported symbologies

Exactly these, each with a read-back test (`crates/ov-codes/src/tests.rs`:
encoded by rxing's writers, drawn into an image, read):

| Id | Symbology |
| --- | --- |
| `qr_code` | QR Code |
| `data_matrix` | Data Matrix ECC 200 |
| `ean_13` | EAN-13 |
| `ean_8` | EAN-8 |
| `upc_a` | UPC-A |
| `upc_e` | UPC-E |
| `code_128` | Code 128 |
| `code_39` | Code 39 |

Other symbologies rxing supports are not enabled.

## Untrusted content

A code's content comes from whatever is in front of the camera. The node
reports it and never interprets it — no URL is opened, no command or path
is used. A test decodes `javascript:alert(1)`, a control character, a
shell command and non-ASCII text verbatim. Length is bounded per code
(Maximum Length) and in count (Maximum Codes). Frontends show text as
text.

## Not claimed

- **No print-quality grading.** No ISO/IEC 15415 / 15416 / 29158 grade,
  contrast, modulation or decode-margin figures: the node decodes.
- **No evaluation on real images.** Tests use clean synthetic symbols
  (one module of several pixels, upright, high contrast). Damaged,
  low-contrast, curved, perspective-distorted or direct-part-marked
  (dot-peen) codes are not evaluated.
- **Positions** are where the decoder located the symbol, mapped into the
  image's frame; their accuracy is not measured.

Tests also cover several codes in one image (each once, in reading
order), positions in a placed image's frame (scale 0.5 and offset),
determinism (same image, same outputs), a symbology filter, a blank
image, an RGB image refused (`unsupported-format`) and Maximum Codes 0
refused (`value-out-of-range`).
