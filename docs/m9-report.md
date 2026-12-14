# Milestone 9: report

What was built, what it brought, what got worse and what is not known. The 51 points
are those of the [specification](specifications/m9-performance-execution-engineering-optimization.md#141-final-m9-report).
Every number was measured; where it comes from stands beside it. One computer: Intel
Core Ultra 7 356H, 16 threads, 31 GB, Windows 11, no graphics card used. Release
builds of one day, nothing else running.

## Speed, memory and copies (1 to 16)

**1. Baseline.** M8.5 (`969cf89`), measured before any change and again, in turns with
M9, at the end: [examples/performance](../examples/performance/README.md). M8.5
compared with itself shows what the method cannot tell apart: 1 to 2 % in one workload.

**2. Profiling.** `ov profile`, the *Performance* tab, `workbench_run`: time that passed
and work done apart, nested runs and iterations, the longest way through the
dependencies, memory once per buffer, copies by kind, what could not be measured.
`ov profile --trace-file` for trace viewers; `ov bench --record` keeps records and
`ov bench-compare` refuses unfair comparisons ([ADR 0076](adr/0076-profiles.md)).

**3. What was slow**, as the profiles showed it, and what was done:

| Found | Done |
| --- | --- |
| A pattern search looked everywhere, with few threads | a position is given up once it cannot reach the score, directions are computed where they are needed, rivals on free threads, the model prepared once per content; the same result to the last bit |
| Every step checked every point of every outline against its type again | the first step that sees a list checks it |
| Regions labelled and measured pixel by pixel | run by run, in bands at the same time |
| Tensors read element by element, colours normalised one by one | line by line, through tables |
| Branches and items one after the other | at the same time where none can see another |
| A crop copied its pixels | a view of its image, unless it is tiny |
| ONNX Runtime's threads kept spinning after a run, and every inference waited for its own watcher, up to 5 ms | they sleep; the watcher is woken at once |

**4. Compact geometry.** [ADR 0039](adr/0039-compact-geometry.md) is finished: the
precision measurement holds 2 896 instead of 13 780 values in 344 instead of 510 KiB.
64 bits stay 64 bits; [ADR 0061](adr/0061-outlines-of-tiny-components.md) is untouched.

**5 and 40. Memory.** The most a process held, with program, libraries and models, while a
workload ran again and again (`memory.mjs`):

| Workload | M8.5, MB | M9, MB |
| --- | ---: | ---: |
| industrial inspection 640x480 | 26 | 27 |
| multiple components 640x480 | 25 | 30 |
| industrial inspection 1920x1200 | 33 | 31 |
| multiple components 1920x1200 | 46 | 50 |
| industrial inspection 4096x3000 | 61 | 53 |
| multiple components 4096x3000 | 143 | 138 |
| 1000 components 4096x3000 | 192 | 155 |
| precision measurement | 21 | 23 |
| edge localization | 21 | 23 |
| calibrated measurement | 26 | 27 |
| raster overlays | 27 | 28 |
| nested functions | 37 | 39 |
| PCB, classical | 58 | 64 |
| PCB, fixed statistics | 185 | 144 |
| PCB, hybrid with fixed statistics | 198 | 157 |
| PCB, trained hybrid | 783 | 786 |
| candle, trained anomaly model | 178 | 177 |
| capsules | 59 | 69 |
| surface of macaroni | 35 | 35 |
| marking of a board | 95 | 100 |
| 1000 additions in 10 chains | 245 | 246 |
| 8 independent branches 4096x3000 | 42 | 43 |

Mostly the same. 1000 components and the two with fixed statistics take a fifth less;
*capsules* takes 10 MB more, several others 1 to 6 MB more.

**6. Allocation.** Not counted by itself. Fewer values and fewer buffers follow from
points 4 and 7; no pool was built, because no profile showed allocation as a cost.

**7. Copies.** Counted by kind in every report. Crops, masks and tensors share their
buffer; what a library forces (padding, format, a tensor for a model) is named as such.
Copies inside OpenCV and ONNX Runtime cannot be seen. Nothing is called zero-copy.

**8. Plans.** `ov plan` says what waits for what and why; the plan has an identity; only
what is asked for runs ([ADR 0073](adr/0073-the-plan-as-data.md)). Steps that nobody
reads are not removed by themselves, and constants are not computed in advance.

**9. At the same time.** Steps and iterations that cannot see each other, one budget of
threads for all ([ADR 0074](adr/0074-one-budget-of-threads.md)). Every report equal to
that with one thread (`parallel.mjs`):

| Workload | 1 thread, ms | 4, ms | 16, ms | 16 against 1 | Memory, 1 → 16 | Stops after its limit (1 / 16 threads) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| industrial inspection 4096x3000 | 46.2 | 31.5 | 29.9 | ×1.54 | 52 → 54 MB | 29 / 14 ms |
| multiple components 4096x3000 | 49.2 | 27.4 | 23.8 | ×2.07 | 131 → 140 MB | 1 / 1 ms |
| 1000 components 4096x3000 | 202 | 85.1 | 61.0 | ×3.31 | 145 → 157 MB | 31 / 1 ms |
| nested functions | 0.03 | 0.03 | 0.03 | ×0.99 | 44 → 44 MB | too short to stop |
| PCB, trained hybrid | 166 | 63.2 | 41.4 | ×4.01 | 784 → 786 MB | 1263 / 1231 ms |
| capsules | 83.3 | 63.8 | 60.9 | ×1.37 | 54 → 68 MB | 16 / 13 ms |
| 8 independent branches 4096x3000 | 134 | 42.3 | 31.7 | ×4.22 | 43 → 44 MB | 7 / 3 ms |

So threads bring 1.4 to 4 times here, and the rest of the gain in the next table comes from
doing less. What was asked to stop while it opened a model answers only when the model is
open, over a second later: ONNX Runtime cannot be interrupted there. Until this measurement
`--threads 1` had not held for parallel parts inside a step; now it does.

**10 and 11. Used again.** By what a step is and is given, never for effects, state or
unnamed files ([ADR 0075](adr/0075-results-used-again.md)). Each step compared with a
fresh run, all equal (`incremental.json`), a trained board inspection:

| Changed | Time | A fresh run |
| --- | --- | --- |
| first run | 81.5 ms | |
| nothing | 0.6 ms | |
| the threshold after the model | 4.5 ms | 79 ms |
| the smallest region | 2.0 ms | |
| the statistics of what is normal | 30.2 ms | |
| the model | 73.1 ms | 111.9 ms |

This demonstration found the one case that was wrong: a network replaced beside an
unchanged resource file had gone unnoticed. Fixed, with a test.

**12 to 15. Every workload, before and after.**

| Workload | M8.5, ms | M9, ms | M9 takes | First run of a process, ms |
| --- | ---: | ---: | ---: | ---: |
| industrial inspection 640x480 | 20.2 | 5.55 | 28 % | 48.1 → 40.9 |
| multiple components 640x480 | 8.32 | 3.82 | 46 % | 35.7 → 33.2 |
| industrial inspection 1920x1200 | 50.3 | 8.60 | 17 % | 78.3 → 44.1 |
| multiple components 1920x1200 | 25.4 | 8.76 | 35 % | 51.9 → 39.8 |
| industrial inspection 4096x3000 | 199 | 29.9 | 15 % | 227 → 64.0 |
| multiple components 4096x3000 | 77.5 | 23.7 | 31 % | 107 → 56.1 |
| 1000 components 4096x3000 | 299 | 59.3 | 20 % | 354 → 103 |
| precision measurement | 0.83 | 0.66 | 79 % | 27.1 → 29.5 |
| edge localization | 23.3 | 7.06 | 30 % | 52.3 → 36.9 |
| calibrated measurement | 20.8 | 10.3 | 49 % | 49.4 → 45.4 |
| raster overlays | 0.24 | 0.23 | no difference shown | 26.0 → 29.8 |
| nested functions | 0.02 | 0.03 | **137 %, slower** | 26.0 → 29.6 |
| PCB, classical | 283 | 49.9 | 18 % | 327 → 129 |
| PCB, fixed statistics | 192 | 44.2 | 23 % | 296 → 160 |
| PCB, hybrid with fixed statistics | 427 | 62.1 | 15 % | 522 → 188 |
| PCB, trained hybrid | 403 | 42.1 | 10 % | 1706 → 1465 |
| candle, trained anomaly model | 38.6 | 23.3 | 60 % | 210 → 197 |
| capsules | 99.4 | 61.2 | 62 % | 153 → 117 |
| surface of macaroni | 23.0 | 14.1 | 61 % | 57.1 → 48.7 |
| marking of a board | 408 | 42.3 | 10 % | 432 → 203 |
| 1000 additions in 10 chains | 0.32 | 0.44 | **137 %, slower** | 34.3 → 38.8 |
| 8 independent branches 4096x3000 | 129 | 31.1 | 24 % | 149 → 63.8 |

Two small workloads got slower: their tiny steps cost 0.01 and 0.12 ms more per
run, because dependencies, copies and reuse are kept account of. A new process that does little
starts 2 to 4 ms later. The times of one series were thrown away and taken again: something
else had used the computer, and the unchanged M8.5 was up to a fifth slower in it.

Where the time of the trained board inspection goes (`stages.json`):

| Stage | M8.5, ms | M9, ms |
| --- | ---: | ---: |
| reading the picture | 5.41 | 5.05 |
| localization | 339 | 21.4 |
| alignment | 1.69 | 1.52 |
| opening the model | 0.37 | 0.41 |
| preprocessing | 10.6 | 2.39 |
| inference | 14.2 | 12.7 |
| postprocessing and region analysis | 5.02 | 1.62 |
| the engine itself | 0.06 | 0.35 |
| **whole** | 379 | 43.5 |
| whole, with full diagnostics | 379 | 45.0 |
| whole, held to one thread | cannot be asked for | 167 |

**16. The same answers.** `equal.mjs` compares the published values of all 22 workloads
between M8.5 and M9 exactly, without tolerance: 22 of 22 equal.

## Automatic optimization (17 to 26)

**17, 18.** Grid, random, local, Bayesian (Gaussian process with expected improvement) and
evolution (NSGA-II); extensions can add others. A search is a file in the dataset with
the workflow as it was; each trial is an ordinary study; it can be stopped and goes on
([ADR 0077](adr/0077-optimization.md), [optimization.md](optimization.md)).

**19. On real pictures** ([all results](../examples/optimization/README.md)). Settings for
finding dents on candles: 0.49 → 0.79 of both classes on 100 development pictures, and
**0.48 → 0.74 on 125 no search had seen**. It still refuses 46 % of good ones, so it is
no candidate for production. Of five ways to search, Bayesian found the most with 60
trials, and the grid the least: one problem, five seeds, no ranking in general.

**20 to 22. Several aims.** Five objectives, 200 trials, 81 of 135 usable ones better than
every other in some respect. Four wishes lead to four different trials: the one with
no errors leaves 95 % of parts to a person; one that nobody looks after rejects 53 % of
good ones; "no defective accepted and at most one in five to a person" has no answer.

**23. Safeguards.** Locked pictures are refused in the service, whoever asks. Every value
has its interval; the analysis says that the best of many trials is partly the
luckiest and which settings are not told apart; a choice needs a reason and becomes a
patch, the final judgement is another operation.

**24, 25. Light.** The small network is right for 0.96 of candles as taken. **One of 255
gray levels more or less makes it 0.85 to 0.88, three make it a guess.** The network
that began with SqueezeNet has 0.84 as taken and 0.78 in the worst of eleven
conditions; neither correction of the light, nor rules, nor better settings came near
that. Computed changes, pictures seen before: no proof for a factory.

**26. Which way a board lies.** Boards turned by 180° get another answer from the trained
classifier in 66 of 89 cases: it had learned the direction, not the defect. Found and
turned upright first, 0 of 89 change. This does not solve the confounding: one single
defective board lies upright in these pictures.

## Finding out and trying (27 to 35)

**27.** Breakpoints with conditions and iterations, pause at a failure or a rejection,
steps into nested runs, watches and expressions without effects
([debugging.md](debugging.md)). A debugged run does one thing at a time, and a native
call is not interrupted.

**28.** A recording keeps events and values within limits and says what is missing. Looking
at it runs nothing ([ADR 0078](adr/0078-recordings.md)).

**29, 30.** An experiment is a copy with its changes listed; taking it over is one patch and
one undo step, refused if the workflow is another by now; agents can only propose it
([ADR 0079](adr/0079-experiments-and-previews.md)). Used for a board that was not
found: 115 → 119 of 120 found. It also showed that the first idea, good for that one
board, made others worse.

**31, 32.** A preview says whether it is `visual`, `approximate`, `exact`, `downstream` or
`full`; only `full` counts as a result. What is out of date is dropped. Times, taken
again at the end:

| Setting moved | Level | First (ms) | Next: median (ms) | Next: slowest (ms) |
| --- | --- | ---: | ---: | ---: |
| Filter, 4096×3000 | exact | 14.7 | 7.9 | 9.6 |
| Filter, 4096×3000 | approximate | 12.0 | 2.2 | 2.7 |
| Threshold, 4096×3000 | exact | 18.6 | 3.2 | 3.5 |
| Threshold, 4096×3000 | approximate | 16.0 | 2.2 | 2.4 |
| Morphology, 4096×3000 | exact | 27.4 | 10.0 | 10.4 |
| Morphology, 4096×3000 | approximate | 18.7 | 0.9 | 1.1 |
| Pattern search, 4096×3000 | exact | 149.3 | 131.1 | 139.2 |
| Caliper search | exact | 0.9 | 0.6 | 0.7 |
| Detection confidence, small model | exact | 49.2 | 0.5 | 0.8 |
| Segmentation class, small model | full | 4.5 | 1.3 | 1.6 |
| Anomaly threshold after a network | full | 96.1 | 5.9 | 6.2 |

**33, 34.** Studies, searches, trainings and indexes are tasks with one lifecycle, seen by
every program ([ADR 0080](adr/0080-tasks.md)). While a workflow computes, zooming and
dragging take as long as without (point 36).

**35.** An index of files and what uses what, comparison of workflows by meaning, what a
change may reach; said to be about structure, not behaviour ([projects.md](projects.md)).

## The window (36 to 39)

Measured by moving a real pointer in CI, on a virtual machine without a graphics card.
**Nobody has measured or judged it on a desk computer.** All numbers with before and
after: [interaction-performance.md](interaction-performance.md).

| | Before | After |
| --- | --- | --- |
| 1000 nodes, move the view: 95 of 100 within | 54.9 ms, 122 late pictures | 24.5 ms, 0 late |
| 1000 nodes, drag a node | 43.8 ms | 29.5 ms |
| 1000 nodes, move a panel's edge | 50.8 ms, 118 late | 24.2 ms, 0 late |
| 50 nodes, zoom | 23.8 ms | 68.2 ms (51.8 in another run) |
| Picture of 12 megapixels, move | – | 11.6 ms |
| Paint a mask | – | 12 ms |
| Scroll 2000 samples | – | 57.9 ms, **26 late** |

Turning the wheel got slower in small graphs in these runs. Most of that time passes in
the browser before the application hears of it, and it varies from run to run by as
much; it is not explained.

## Verification (41 to 47)

**41.** `ov-ext-example`, with `ov-core` as its only dependency: a search strategy, a smaller
preview, a prepared node, what a difference of its resource means, files that are
named. It is run by tests. It is compiled in; loading extensions while running is M11.

**42, 43.** `crates/ov-cli/tests` and `crates/ov-mcp/tests`, the latter also over the real
protocol. All 18 abilities asked for are there; an agent cannot release a model, take an
experiment over or unlock a partition.

**44.** 28 graphical scenarios in CI on Windows, with checks of what they did. They found a
defect of the application in M9: an answer about the layout brought a closed
document back.

**45.** The independent showcase is as it was accepted in M6.5. **No independent check of M9
took place.**

**46, 47.** [Deferrals](m9-acceptance-review.md#what-earlier-milestones-left-and-where-it-stands),
[all 150 criteria](m9-acceptance-review.md).

## What remains (48 to 51)

**48. Limits.** The points above marked as such, and:
- one computer and no graphics card for all times; CI for the window;
- several cameras on one computer, and priorities between runs, are M10 and M11;
- ONNX Runtime keeps the number of threads it was prepared with;
- a file replaced by one of equal length and times goes unnoticed on Windows;
- memory inside native libraries and processor time per step are not measured;
- an approximate preview of a pattern search does not exist.

**49. Deferrals proposed.** None for M9. What was deferred before keeps its date: physical
validation by M12, training on a graphics card by M17.

**50. State.** Branch `claude/m9-performance-engineering-optimization`, draft
[pull request](https://github.com/UnknownAPI/OpenVision/pull/11); the final commit and its
CI run stand in its description.

**51. Ready for M9.25.** The services, the state of gestures and the tests are there;
[what is ready and what is missing](m9.25-handoff.md). First should come a person at a
desk computer who says how it feels.
