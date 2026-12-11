# Independent verification of the M6.5 corrections

These are the showcase's own checks of the fixes that the M6.5 implementer
made to the findings in [../platform-assessment.md](../platform-assessment.md).
Each fix commit was built in a separate detached worktree, with release
`ov`/`ov-mcp` (OpenCV and ONNX Runtime) and, for desktop items, a debug
`openvision-studio`. It was then measured against the baseline `dbd3060`.
No showcase rule or threshold was re-tuned on held-out data after a fix.

## Final head

`a43f8e1` (last code change `91b66c4`). Between `2d3e143` and `a43f8e1`
only an e2e script, `fixtures/pretrained/verify.mjs` and documents
changed, which `git diff --stat` confirms.
[a43f8e1/cross-check.json](a43f8e1/cross-check.json) comes from
`scripts/cross-check.mjs` and is identical to
[2d3e143/cross-check.json](2d3e143/cross-check.json):

- suites: 35/35 cases (five applications, three reproductions);
- utility variants on held-out images: 300/300 outcomes as recorded;
- transducer probe: 100/100 identical to `f31d8a4`;
- MCP checks of D2, D3, D6, G8 and G12: as verified, with every refusal
  carrying its expected code.

## Findings

| Finding | Fixed in | Verified | Result |
| --- | --- | --- | --- |
| D1 Blobs on tiny or placed components | 75daafe, 173ca70, a5c9c7e | [75daafe](75daafe/README.md), [173ca70](173ca70/README.md), [a5c9c7e](a5c9c7e/README.md) | Tiny-component suite 2/10 → 14/14; placed masks complete; hybrid held-out metrics unchanged. Open: `contour_area`/circularity of thin shapes still follow the walk (ADR 0061 open question) |
| D2 Nested plots over MCP | a5c9c7e | [a5c9c7e](a5c9c7e/README.md) | 0 → 7 plots, per-iteration paths, stale-image after a new run |
| D3 Optional intermediate images | a5c9c7e | [a5c9c7e](a5c9c7e/README.md) | `inspect.difference?` listed and previewed |
| D4 Implausible circle fits | f31d8a4 | [f31d8a4](f31d8a4/README.md) | 96/100 identical; 4 fits refused as implausible_center; classical PCB balanced accuracy 0.67 → 0.69. Follow-up: the M6.5 example `ai_localized_measurement` needed `2d3e143`; the showcase does not have that problem (see below) |
| D5 Status line, "layout changed" | a6ae96b | [a6ae96b](a6ae96b/README.md) | Text and screenshots from the running app |
| D6 Batch agreement | 1d5e947, 94abdf4 | [1d5e947](1d5e947/README.md) | Matches an independent count; MCP equals CLI |
| G1 Image size | 94abdf4 | [94abdf4](94abdf4/README.md) | `std.image.info` replaces the tensor work-around; 100/100 identical |
| G2 gray32f → gray8 | 94abdf4, a6ae96b | [94abdf4](94abdf4/README.md) | `to_gray8` → Otsu works, 0 NaN. Infinity handling not checked |
| G6 Expression utilities, enum `to_string` | 94abdf4 | [94abdf4](94abdf4/README.md) | `count`, `replace`/`upper`/`trim` reproduce the offline results |
| G8 Batch overrides | 1d5e947 | [1d5e947](1d5e947/README.md) | Surface batch with `-i` equals per-image `ov run`, 100/100 |
| G11 Model reopened per run | 75daafe | [75daafe](75daafe/README.md) | `ai.model.open` 36–59 ms → 0.55–1.8 ms per warm run |
| G12 `save_workflow` into new folders | 94abdf4, a6ae96b | [94abdf4](94abdf4/README.md), [a6ae96b](a6ae96b/README.md) | `.`/`..` refused before anything is created |
| Overlay labels | a6ae96b | [a6ae96b](a6ae96b/README.md) | Per-layer and global switches, screenshots |

G3, G4, G5, G7, G9, G10 and G13 were not verified here. Where M6.5 plans
them (G13 in `docs/desktop.md`, dataset bias in the M8 specification),
only the plan exists.

## Remaining showcase finding

In `pcb-inspection`, a transducer ring that is found and refused as
implausible is reported as "transducer ring not found". Its fit status
gives the reason. The outcome (`bad`) is correct, and the wording is
left as it is so that the evaluated rule does not change after the
held-out run.
