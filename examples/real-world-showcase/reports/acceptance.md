# Acceptance criteria

Statuses: **Done**, **Partial**, **Blocked**, **Unavailable**, **N/A**
(not applicable, with a reason). Evidence paths are relative to
`examples/real-world-showcase/`.

| # | Criterion | Status | Evidence |
| --- | --- | --- | --- |
| 1 | Independent feature branch or worktree | Done | Worktree `../OpenVision-showcase`, branch `claude/real-world-industrial-showcase`; the M6.5 checkout was only read |
| 2 | Exact baseline commit recorded | Done | `dbd3060` (M6.5 branch head when the showcase started; `main` was `019309f`); README, assessment |
| 3 | No active development work overwritten | Done | No file of the other checkout written; its uncommitted changes untouched; only its pretrained cache read (hash-checked) |
| 4 | Actual capability catalog inventoried | Done | 445 nodes, 153 types, 8 extensions, 35 functions, 7 operations (`ov nodes --json`); [feature-coverage.md](feature-coverage.md) lists the 72 node types used |
| 5 | Dataset licences verified | Done | [datasets/visa.manifest.json](../datasets/visa.manifest.json) `license_checked` (CC BY 4.0, AWS registry and spot-diff README, 2026-12-11) |
| 6 | Model-weight licences verified | Done | SqueezeNet 1.0 BSD-2-Clause and PP-OCRv5 Apache-2.0, as recorded in `fixtures/pretrained/manifest.json` at the baseline; carried into each `*.ovmodel.json` |
| 7 | Dataset acquisition reproducible | Done | `scripts/visa.mjs plan/fetch/extract/subsets`: resumable, size and SHA-256 pinned, deterministic profiles |
| 8 | Model acquisition reproducible | Done | `scripts/prepare-models.mjs`: hash-checked against the manifest, resources created by `ov resource create` |
| 9 | Large datasets not committed | Done | `cache/` is ignored by Git; only result JSON, small screenshots and a 30-byte reproduction are committed |
| 10 | Real public inspection images used | Done | VisA PCB1, capsules, candle, macaroni1 |
| 11 | Ground truth separate from predictions | Done | Masks enter only the `gt_*` nodes of `evaluate_*` workflows; `inspect_*` workflows have no ground-truth input |
| 12 | Tuning and evaluation samples separated | Done | `tuning` profile only for thresholds; `evaluation` excludes it ([results.md](results.md)) |
| 13 | PCB inspection | Done | [pcb-inspection](../pcb-inspection), [hybrid-inspection](../hybrid-inspection), [identification](../identification) |
| 14 | Multi-component inspection | Done | [multi-component](../multi-component): per-capsule `for_each`; accuracy poor, analysed in results |
| 15 | Classical surface inspection | Done | [surface-inspection](../surface-inspection) with pixel metrics |
| 16 | Professional geometric measurement | Partial | Board width/height, hole diameters, transducer spacing ([results/pcb-measurement-spread.json](results/pcb-measurement-spread.json)); no calibration or repeated images, so no repeatability study and no physical units |
| 17 | Pattern matching | Done | Persistent shape pattern trained, saved and searched over ±180° (pcb, hybrid, identification) |
| 18 | Feature matching or registration | Done | ORB, ratio test, similarity estimate and RMS in `inspect_board` |
| 19 | Dynamic fixtures | Done | `std.fixture.found_in` from the pattern pose (pcb) |
| 20 | Fixture-relative ROIs | Done | Pins, crystal, holes, transducers (pcb); marking region (identification) |
| 21 | Calipers and fitting | Done | `std.find.circle`, `std.find.rectangle` (pcb); caliper profile plot read over MCP ([results/mcp-plot-probe.json](results/mcp-plot-probe.json)) |
| 22 | Blob and contour analysis | Done | Anomaly regions, capsules, surface parts, MCP part count |
| 23 | Reusable inspection functions | Done | 17 subgraphs; `align_board`, `locate_board`, `extract_features` shared by several applications (`scripts/library.mjs`); no cross-file library exists (G7) |
| 24 | Meaningful control flow | Done | `if` (localised or not; ground truth or not), `for_each` with `keep` (references, holes, capsules), `call` |
| 25 | Multiple structured component results | Done | Per-capsule kind/status/reason/geometry; PCB findings; parallel lists because structure types cannot be declared (G9) |
| 26 | Non-binary outcomes | Done | good / manual_review / bad / unknown in every application |
| 27 | Actual neural-network inference | Done | SqueezeNet (anomaly, hybrid) and PP-OCRv5 (identification) on ONNX Runtime 1.32 CPU |
| 28 | AI detection or localisation | Unavailable | No pinned detector knows industrial classes, and OpenVision cannot train one; localisation is classical (pattern) in every application |
| 29 | AI segmentation | Partial | The anomaly mask is a learned per-pixel segmentation of deviations (hybrid Dice 0.583); no semantic or instance model for industrial classes |
| 30 | Anomaly inspection | Done | [anomaly-inspection](../anomaly-inspection) on 4 categories; hybrid |
| 31 | Hybrid classical and AI inspection | Done | [hybrid-inspection](../hybrid-inspection): AUROC 0.914 against 0.847 AI only |
| 32 | OCR or industrial identification | Done | [identification](../identification): board marking read on 89 localised held-out boards, 50 exact, 87 up to O/0 ([results/ocr-pcb1-evaluation.json](results/ocr-pcb1-evaluation.json)); barcodes not demonstrated |
| 33 | Arbitrary numerical inference | Done | Intermediate feature maps, tensor slice/reshape/reduce/concatenate, per-cell statistics exported as tensor resources |
| 34 | Persistent resources | Done | Pattern (`*.ovpattern.json`), model resources, statistics tensors (`ov resource export`) |
| 35 | Vector overlays | Done | [media/capsules-overlays-viewer.png](media/capsules-overlays-viewer.png), [media/surface-overlays-viewer.png](media/surface-overlays-viewer.png) |
| 36 | Raster overlays | Done | [media/hybrid-anomaly-aligned-heatmap-viewer.png](media/hybrid-anomaly-aligned-heatmap-viewer.png) |
| 37 | Diagnostic plots | Partial | Caliper profile read with `plot_output` for a top-level find; plots inside subgraphs are unreachable (D2) |
| 38 | Dataset playback | Done | Desktop dataset tab, a sample clicked and run ([media/hybrid-anomaly-dataset-run.png](media/hybrid-anomaly-dataset-run.png)) |
| 39 | Dataset batch execution | Done | `ov batch` ([results/batch-hybrid-pcb1-quick.json](results/batch-hybrid-pcb1-quick.json)), MCP `run_batch` ([mcp-session.md](mcp-session.md)) |
| 40 | CLI execution | Done | All evaluations run through `ov run/bench/batch/test/resource` |
| 41 | MCP workflow engineering | Done | [mcp-session.md](mcp-session.md): 28 real tool calls, from an empty document to a saved workflow |
| 42 | Actual desktop execution | Done | Debug build of `openvision-studio` with OpenCV and ONNX Runtime; runs completed in the app (status bar in the screenshots) |
| 43 | Actual screenshots | Done | [media/](media), taken from the running application through the WebView2 DevTools protocol (`scripts/desktop-screenshots.mjs`) |
| 44 | Debugging exercise | Done | [../tutorials/debugging.md](../tutorials/debugging.md) |
| 45 | Numerical and evaluation metrics | Done | AUROC, F1, FA/FR, balanced accuracy, Dice/IoU, read rates ([results.md](results.md)) |
| 46 | Classical vs AI compared | Done | [results.md](results.md): PCB1 classical / AI / hybrid / orientation baseline; macaroni1 and candle classical vs AI |
| 47 | Performance benchmarks | Done | [results/benchmarks.json](results/benchmarks.json), [results/memory.json](results/memory.json) |
| 48 | Feature-coverage matrix | Done | [feature-coverage.md](feature-coverage.md), [feature-coverage.json](feature-coverage.json) |
| 49 | Usability and correctness findings | Done | [platform-assessment.md](platform-assessment.md): 6 defects, 13 gaps, usability findings, priorities |
| 50 | Workflows, docs, tests committed and pushed | Done | Branch `claude/real-world-industrial-showcase`; remote head checked against `git rev-parse HEAD` after each push |
