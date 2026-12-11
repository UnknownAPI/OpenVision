# ADR 0043: Diagnostic plots are registered per type and drawn generically

Status: accepted (M6-G)

## Context

A caliper's result is only trustworthy if a person can see why it found
what it found: the intensity profile across the caliper, the gradient,
which candidates passed the contrast threshold, which were rejected (wrong
transition, not selected, unpaired) and where the edge was expected. The
same need will come back for fit residuals, histograms of a region,
spectra, SPC charts of a dataset and anything a third-party extension
measures along a line.

Frontends keep no per-type code (invariant 3), nothing in the engine knows
a node type (invariant 2), and images or large arrays never pass through
JSON (invariant 6). The M5 profile chart draws image samples along a line
the person draws; it knows nothing about calipers.

## Alternatives

1. **A caliper chart in the frontend** that reads `std.caliper_profile`'s
   fields. Quick, but per-type frontend code; every new chart repeats it
   and no extension can add one.
2. **Plots as output values** (a `Plot` type nodes return). The data would
   be computed on every run whether anybody looks or not, travel in every
   run view, and a workflow could depend on a presentation.
3. **A registered plot per type, computed on request** (chosen). An
   extension registers `PlotDefinition::new(type, draw)`; `draw` turns a
   value into a `Plot` of plain numbers: axes with labels and units,
   series on a left or right axis, markers with a state, horizontal levels
   and where the x axis lies in an image. The session lists which outputs
   have plots and computes one when a frontend asks for it.

## Decision

- `ov_core::plot`: `Plot`, `PlotAxis`, `PlotSeries` (`y` may have gaps),
  `PlotMarker` with `MarkerState` (`candidate`, `accepted`, `rejected`,
  `expected`) and a `detail` saying why, `PlotLevel`, `PlotPlacement`
  (`along`: frame, from, to, x range, half width). Numbers only: no
  colours, no styles. Frontends tell states apart by shape and word, not
  colour alone.
- `Registrar::register_plot`: at most one per type, for a type the
  extension registers itself; the catalog marks the type (`plot: true`).
  The draw function is called through `catch_unwind` (ADR 0017).
- `Registry::plot_entries(value)` finds plottable values in the value, in
  list items, optionals and structure fields (at most `MAX_PLOTS` = 1000,
  labelled `item i` or by field), so a find tool's list of 32 caliper
  profiles is 32 plots without any code for lists. `plot_of(value, i)`
  draws one and bounds it to `MAX_PLOT_POINTS` = 4000 per series by
  min/max decimation, recording `decimated_from`: the display is bounded,
  the value keeps every sample.
- `OutputView::plots` lists the entries of the outputs of the last
  finished run; `Session::output_plot(node, port, index)` computes one
  from the retained value. `node` is the node's path: its id at the top
  level, inside subgraph runs the steps that lead there (`call/0/hole`,
  the keys of `RunView::nested_outputs`, bounded by `Host::record`).
  Amended for the showcase's D2: plots of nested nodes were first not
  reachable at all, so an agent could not read the caliper profiles of a
  workflow that measures inside subgraphs. Values are released with the run, like
  exportable resources (ADR 0042); errors are `plot-unavailable` and
  `plot-failed`.
- The same operation everywhere: the desktop's `output_plot` command and
  generic `PlotView` (series legend, two axes with units, levels, markers,
  hover readout, cursor, x zoom); MCP `plot_output` and
  `run_workflow`'s `spatial.plots`.
- A plot placed `along` an image links to the viewer: the cursor and the
  selected marker are drawn over an image of that frame (`plotFocus`).
- The standard library plots `std.caliper_profile` (centre line,
  projected, smoothed, gradient; ±minimum contrast; every candidate with
  what the caliper did with it; the expected distance). The example
  extension plots its dimension report, proving the contract from
  `ov-core` alone.

## Consequences

- New charts need no frontend change: a residual plot of a fit, a
  spectrum, an SPC chart of a dataset are a `register_plot` each.
- Plots cost nothing until asked for; a run view only carries their count
  and labels.
- A caliper's profile became richer (`center`, `projected` — formerly
  `raw` —, `outside`, `min_contrast`, `expected`, `candidates`,
  `candidate_status`). Workflows reading `profile.raw` must read
  `profile.projected`; no example or test suite did.

## Open questions

- Plots of nested runs (inside a loop body) are not listed yet: only the
  top-level outputs of a finished run.
- Scatter plots with two numeric axes (residual vs angle) fit the
  contract (`SeriesKind::Points`) but no frontend chart draws points
  differently from lines yet beyond their kind.
- A dataset-level plot (SPC across images) needs the batch report to keep
  values, which it deliberately does not.
