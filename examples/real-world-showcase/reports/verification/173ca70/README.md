# Independent verification of 173ca70 (cell outlines for thin lines)

Follow-up to [../75daafe](../75daafe): observation 1 there was that thin
lines kept a degenerate outline. Same builds and method: release, OpenCV
and ONNX Runtime, in a separate detached worktree.

| Check | dbd3060 | 173ca70 |
| --- | --- | --- |
| [repro/blobs-tiny-component](../../repro/blobs-tiny-component), now 14 cases (adds a 5-pixel line, a 4-pixel diagonal, a one-pixel-wide L, a block with a one-pixel spike) | 6 of 14 | **14 of 14** |
| Showcase suites, D1 placed-mask and D4 reproductions (21 cases) | — | 21 of 21 |

Outlines on `173ca70`:

| Component | Outline | Assessment |
| --- | --- | --- |
| 3 pixels in a row | (1,1) (4,1) (4,2) (1,2) | cell rectangle: fixed |
| 5 pixels in a row | (1,1) (6,1) (6,2) (1,2) | cell rectangle: fixed |
| 4 pixels on a diagonal | staircase of the cells, pinched at the 3 shared corners | cell outline as documented in ADR 0061 |
| One-pixel-wide L (3 down, 3 across) | (1.5,1.5) (1.5,2.5) (2.5,3.5) (3.5,3.5) (2.5,3.5) (1.5,3.5) (1.5,2.5) | **not fixed**: the walk through the centres cuts the inner corner, encloses 0.5 px² and therefore keeps a self-overlapping outline; `contour_area` 0.5 and `circularity` 0.11 for a shape that encloses nothing |
| 3×3 block with a 3-pixel spike | the block's walk, then out along the spike and back | the open question in ADR 0061, as described |

Pixel count, area, centroid and bounds are correct for all of them.

The bent one-pixel-wide line is the shape a real mask most often has after
thinning or along a scratch. It falls between the two rules: it is not a
line (so it does not get cells), and its walk encloses area only because
the walk takes a diagonal shortcut. A test on the walk that does not depend
on enclosed area (for example, every pixel lies on the walk and the walk
retraces itself) would cover it together with the spike case.
