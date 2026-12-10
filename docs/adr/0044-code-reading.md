# ADR 0044: Code reading through rxing in its own extension

Status: accepted (M6-H, 2026-12-10)

## Context

Milestone 6 asks for code reading — QR Code, 1D barcodes and Data Matrix —
with typed results that include raw bytes, content treated as untrusted,
deterministic tests, the supported symbologies recorded precisely, and no
claims of print-quality grading.

## Alternatives evaluated

| Option | Symbologies | Raw bytes | Builds | Licence | Finding |
| --- | --- | --- | --- | --- | --- |
| OpenCV `objdetect` (4.14, already in the pinned vcpkg build with quirc) | QR (`QRCodeDetector`, `QRCodeDetectorAruco`), EAN-8/13, UPC-A/E (`BarcodeDetector`) | `detectAndDecodeBytes` exists in C++ but is **not bound** by the `opencv` crate 0.102 (checked in the generated `objdetect.rs`); only `String` results | OpenCV builds only | Apache-2.0 | no Data Matrix; no raw bytes; nothing in core builds |
| rxing 0.9.4 (pure Rust port of ZXing) | QR, Data Matrix, Aztec, PDF417, MaxiCode, EAN/UPC, Code 128/39/93, ITF, Codabar | data codewords (`getRawBytes`) | every build, no native code | Apache-2.0; 30-odd dependencies, MIT/Apache/Unlicense/BSD-3 | QR, Data Matrix, EAN-13 and Code 128 decoded from a luma buffer with positions in a probe |
| libdmtx | Data Matrix only | yes | native C library | BSD-2-Clause | a second native dependency for one symbology |
| ZBar | 1D, QR | yes | native | LGPL-2.1 | licence unsuitable for static linking |
| rqrr | QR only | yes | pure Rust | MIT/Apache | one symbology |

## Decision

Code reading is the extension `openvision.codes` (`crates/ov-codes`),
backed by rxing with only the `qrcode`, `datamatrix`, `oned`, `decoders`,
`encoders` (tests), `multi_barcode_readers` and `encoding_rs` features — no
image, client-support or rayon features. It depends on `ov-core` only and
uses `std.point2d` by its id (it requires `openvision.std`), like every
other extension; the CLI, MCP server and desktop load it.

Enabled symbologies are exactly those with a read-back test: QR Code,
Data Matrix, EAN-13, EAN-8, UPC-A, UPC-E, Code 128, Code 39. Others rxing
supports (Aztec, PDF417, MaxiCode, Code 93, ITF, Codabar, RSS) are not
offered until they have tests.

## Consequences

- Code reading works in every build, without OpenCV.
- One node, `codes.read`; results are `codes.code` values (symbology,
  text, raw bytes, truncation flag, points, centre) with an overlay.
- Content is data: bounded (Maximum Length), never interpreted.
- No grading (ISO/IEC 15415/15416): the extension decodes only.

## Open questions

- Accuracy on real, printed and marked codes (damaged, low contrast,
  perspective, DPM dot-peen Data Matrix) is not evaluated; tests use
  synthetic, clean symbols.
- Whether to expose rxing's per-symbol metadata (error-correction level,
  structured append, ECI) as fields.
- An OpenCV adapter (QR, EAN/UPC) could be compared once the byte API is
  bound.
