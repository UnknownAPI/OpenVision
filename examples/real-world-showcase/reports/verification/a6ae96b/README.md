# Independent verification of a6ae96b (G12 follow-up, D5 and overlay labels)

Release `ov`/`ov-mcp` and a debug desktop build (`openvision-studio`,
OpenCV and ONNX Runtime) of `a6ae96b`, in a separate detached worktree.
The screenshots below were taken from the running application through
the WebView2 DevTools protocol (`scripts/desktop-screenshots.mjs`,
`OV_STUDIO` pointing at that build).

## G12: `save_workflow` with `create_folders`

[save-folders.json](save-folders.json), from `scripts/verify-save-folders.mjs`
(it now also removes the leftovers of earlier runs before starting):

| Path | 94abdf4 | a6ae96b |
| --- | --- | --- |
| `cache/proto/g12/x/../../g12-escape/a.ovflow.json` | saved, folder created | refused `invalid-arguments`, nothing created |
| `cache/proto/g12/./dot/a.ovflow.json` | saved | refused `invalid-arguments` |
| `cache/../../…`, `cache/proto/../../../…` | refused `path-outside-roots` | refused `invalid-arguments` (checked before the root), nothing created |
| missing folder without the option | `not-found` | `not-found` |
| missing nested folders with the option | saved | saved |

The stated contract and the behaviour now agree.

## D5: status line

The viewer's status text, read from the running application:
`frame board at (-500, -380)` (it was `frame boardat (−500, −380)`).

![Aligned board with heat map, a6ae96b](media/hybrid-anomaly-aligned-heatmap-viewer.png)

Compare with the original
[../../media/hybrid-anomaly-aligned-heatmap-viewer.png](../../media/hybrid-anomaly-aligned-heatmap-viewer.png).

## D5: "layout changed"

After opening and running a showcase workflow the status bar reads
`Saved · layout changes not saved` (it was `Saved (layout changed)`).
The M6.5 owner found that a session reports a clean layout right after
opening. The change therefore comes from the application (run values of
inputs belong to the layout). That cause is the owner's analysis and was
not re-traced here.

## Overlay labels

The capsules view that the assessment called cluttered (38 overlays):

| Labels on | Labels of the `boxes` layer off | "no labels" (all text off) |
| --- | --- | --- |
| ![](media/capsules-labels-on.png) | ![](media/capsules-labels-boxes-off.png) | ![](media/capsules-labels-all-off.png) |

The per-layer switch removes that layer's text ("oriented bounds"). The
global switch removes all text, including the item numbers. Outlines,
boxes and axes stay, and the overlay count stays at 38.

## Not checked here

The tooltip of the status text; the to_gray8 infinity handling; the M8
specification, the G13 plan, the anomaly-method renaming and the
benchmark comparison (documents in the M6.5 branch, item 15–17).
