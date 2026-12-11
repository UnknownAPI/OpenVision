# Independent verification of a88ba7e and a5c9c7e (D2, D3, bent thin lines)

Built at `a5c9c7e`, which contains `a88ba7e`. Release build with OpenCV and
ONNX Runtime, in a separate detached worktree. The baseline control is
`dbd3060`.

## D2 and D3 over MCP on the real PCB inspection

`scripts/verify-nested-mcp.mjs` opens `pcb-inspection/inspect_pcb.ovflow.json`
in `ov-mcp`. Every measurement of that workflow is nested:
`inspect` (if) → `inspect_board` → `holes` (for_each) → `inspect_hole` → `find`.
Results: [nested-mcp.json](nested-mcp.json) and
[../dbd3060-control/nested-mcp.json](../dbd3060-control/nested-mcp.json).

| Step | dbd3060 | a5c9c7e |
| --- | --- | --- |
| Plots listed by `run_workflow` | **0** | 7: `inspect/0/board` (48 calipers), `inspect/0/left` and `/right` (36 each), `inspect/0/holes/0…3/find` (16 each) |
| One path per loop iteration | — | yes, 4 distinct hole paths |
| `plot_output` on `inspect/0/left.profiles` | — | served: series, accepted and rejected edges, expected position, frame `image` |
| Malformed path `inspect/x/left` | `invalid-arguments` (not an identifier) | `invalid-arguments`: "is no node path: a node id, or inside subgraph runs `call/0/node`" |
| Path to a node that does not exist | — | `plot-unavailable`, with the rule for releasing results |
| Image inside the optional output `difference` | **not listed** | listed as `inspect.difference?`; `get_image` returned a PNG preview ([nested-difference.png](nested-difference.png), the golden-template difference of board 039) |
| Plot after a second run on another board | — | the second run's plot (different edge contrasts) |
| First run's image handle after the second run | — | refused: `stale-image` |

At `dbd3060` images of nested nodes such as `inspect/0/care.mask` were
already listed. Only images inside values (optional, list, struct) were
missing.

Not checked here: the desktop inspector's nested plots, lists and structs
holding images (the PCB workflow has only an optional), and the 64-image cap.

## D1: bent thin lines and spikes

| Component | 173ca70 | a5c9c7e |
| --- | --- | --- |
| One-pixel-wide L | self-overlapping walk through the centres | cell outline (1,1) (2,1) (2,3) (4,3) (4,4) (1,4) |
| 3×3 block with a 3-pixel spike | walk out along the spike and back | cell outline (1,1) (4,1) (4,2) (7,2) (7,3) (4,3) (4,4) (1,4) |
| Straight and diagonal lines | cell outlines | unchanged |

The tiny-component suite passes 14 of 14. The showcase suites and the D1 and
D4 reproductions pass 21 of 21.

One remaining inconsistency, documented as an open question in ADR 0061:
`contour_area`, `perimeter` and `circularity` are still those of the walk
through the pixel centres. For the L they are 0.5 px² and 0.11, while the
published outline polygon encloses 5 px². A consumer that computes the
outline's own area gets a different number from `contour_area`.
