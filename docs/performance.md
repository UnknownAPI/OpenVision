# Performance

How OpenVision runs a workflow, how to find out where time goes, and what is
done so that nothing is computed that need not be. Measurements of releases are
in [benchmark-results.md](benchmark-results.md); how they are made in
[examples/performance](../examples/performance/README.md).

## Finding out

```sh
ov plan part.ovflow.json                       # what runs when, and what waits for what
ov profile part.ovflow.json -i image_path=a.png # where time and memory went
ov reuse part.ovflow.json -i image_path=a.png  # what a second run computes again, and why
ov bench part.ovflow.json -i image_path=a.png --record bench --label before
ov bench-compare bench/0001.json bench/0002.json
```

Begin with the profile. It lists nodes by the work of their own, without what
ran inside them, marks the **critical path** (only making those steps faster
makes the whole faster), says how many times faster more threads could make it
at most, which images were copied and why, and what it could not measure. One
node with 80 % of the work is the place to look; a node off the critical path is
not, however slow.

**Only release builds say anything about speed.** A debug build is many times
slower, and not evenly. `ov profile` in a debug build is for the order of things.

**A difference is one only if it is larger than the noise.** `bench-compare`
tests that and refuses records of other computers, builds or methods
([benchmarking.md](benchmarking.md), [ADR 0076](adr/0076-profiles.md)).

## What the engine does by itself

| | |
| --- | --- |
| Steps at the same time | Steps that do not wait for each other run at once, and iterations of a loop that do not depend on each other. Results, errors and their order are the same as one after the other ([ADR 0074](adr/0074-one-budget-of-threads.md)) |
| One budget of threads | The engine, its nodes and parallel parts of nodes share it. What is too short to be worth a thread gets none |
| Nothing twice in a loop | Steps of a body that depend on nothing that changes run once |
| Images are shared | A crop and a region are views; nothing is copied until a backend needs other memory, and those copies are counted |
| Effects stay in order | Nothing is dropped or reordered that acts on the outside |

`--threads 1` runs one after the other, to compare. Under the debugger a run
does one thing at a time.

## Results used again

In the editor, in previews, experiments and where a study asks for it, the
result of a step is used again when everything it depends on is the same: node,
versions, settings, inputs, and the files it names ([ADR
0075](adr/0075-results-used-again.md)). A plain `ov run` computes everything.

`ov reuse` says why a result was not used again:

| Reason | |
| --- | --- |
| an input changed, the step changed, a file changed | named |
| `cheap` | computing it costs less than looking it up (under 50 µs) |
| `effects`, `state`, `not_deterministic` | by the nature of the node |
| `file_in_motion` | a file it read was written less than two seconds before |
| `too_large`, or it had to make room | the cache holds 512 MiB in an editor |

A node of an extension that reads a file has to name it, or nothing after it is
used again ([extension-sdk.md](extension-sdk.md)). A file that names others is all
of them: a model resource counts with its network and the data beside it, so that
a network replaced under the same resource is noticed. What is named by a step
counts for that step, not for others that ran before it.

## Previews

From the request to the answer, each step with a value not seen before. Intel
Core Ultra 7 356H, 16 threads, Windows 11, release build with OpenCV and ONNX
Runtime, 2026-12-13; every measurement is in
[`results/previews.json`](../examples/performance/results/previews.json)
(`node previews.mjs`).

| Setting moved | Level | First (ms) | Next: median (ms) | Next: slowest (ms) |
| --- | --- | ---: | ---: | ---: |
| Filter, 1920×1200 | exact | 10.2 | 2.4 | 3.1 |
| Filter, 4096×3000 | exact | 14.3 | 7.6 | 9.9 |
| Filter, 4096×3000 | approximate | 12.1 | 2.3 | 2.5 |
| Threshold, 1920×1200 | exact | 4.0 | 0.7 | 0.9 |
| Threshold, 4096×3000 | exact | 17.5 | 3.3 | 3.3 |
| Morphology, 4096×3000 | exact | 27.3 | 9.9 | 10.6 |
| Morphology, 4096×3000 | approximate | 19.3 | 1.1 | 1.2 |
| Pattern search, 1920×1200 | exact | 41.3 | 28.0 | 30.0 |
| Pattern search, 4096×3000 | exact | 155.7 | 130.5 | 143.1 |
| Caliper search | exact | 1.0 | 0.6 | 0.6 |
| Detection confidence (small model) | exact | 48.8 | 0.6 | 2.4 |
| Segmentation, after the model (small model) | full | 4.4 | 1.3 | 3.8 |
| Anomaly threshold after a network (a real board) | full | 96.4 | 6.1 | 62.0 |

The first answer includes reading the image and loading the model. After that a
threshold behind a model does not run the model: 6 ms against 96. A pattern
search over 4096 × 3000 is the exception: it has no approximate preview, since a
smaller picture would find other poses, and it is the search itself that takes
the time. On images that fit a smaller size the approximate level gains little
below two million pixels: reducing them costs as much as a threshold.

This is the backend's share. Sending the picture to the window and drawing it
come on top ([image-viewer.md](image-viewer.md)). These are measurements of one
computer, not promises.

## Making a workflow faster

1. Inspect less: a region after a fixture instead of the whole image. The
   outline of a part does not need the background.
2. Put the cheap test first, and the expensive one behind a branch.
3. Take what does not change out of a loop. (The engine does it for steps of a
   body; a whole function that is called with the same values is not seen.)
4. Give a pattern search the angles and scales that occur, not all there are.
   That changes what is found: check it with a test suite.
5. Several models at once share the processor and can be slower together than one
   after the other.

None of this may loosen a tolerance. Run the tests and, where there is one, the
study before and after.
