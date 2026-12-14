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

`--threads 1` keeps the whole process to one thread, inference too, to compare.
Under the debugger a run does one thing at a time.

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
Runtime, 2026-12-14; every measurement is in
[`results/previews.json`](../examples/performance/results/previews.json)
(`node previews.mjs`).

| Setting moved | Level | First (ms) | Next: median (ms) | Next: slowest (ms) | Memory, one step (MB) | twelve steps (MB) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Filter, 1920×1200 | exact | 21.2 | 3.5 | 4.3 | 25 | 50 |
| Filter, 1920×1200 | approximate | 5.3 | 2.7 | 3.0 | 20 | 23 |
| Threshold, 1920×1200 | exact | 5.0 | 1.7 | 2.1 | 25 | 50 |
| Threshold, 1920×1200 | approximate | 6.4 | 3.0 | 3.5 | 25 | 25 |
| Morphology, 1920×1200 | exact | 7.5 | 3.5 | 3.8 | 30 | 57 |
| Morphology, 1920×1200 | approximate | 5.9 | 2.0 | 2.3 | 26 | 27 |
| Filter, 4096×3000 | exact | 28.3 | 10.2 | 12.9 | 55 | 191 |
| Filter, 4096×3000 | approximate | 15.1 | 4.7 | 5.2 | 41 | 41 |
| Threshold, 4096×3000 | exact | 18.3 | 4.1 | 5.7 | 55 | 191 |
| Threshold, 4096×3000 | approximate | 19.1 | 4.8 | 5.0 | 55 | 56 |
| Morphology, 4096×3000 | exact | 26.4 | 11.9 | 12.5 | 80 | 216 |
| Morphology, 4096×3000 | approximate | 19.0 | 2.6 | 2.9 | 56 | 62 |
| Pattern search, 1920×1200 | exact | 62.4 | 39.3 | 47.2 | 25 | 26 |
| Pattern search, 4096×3000 | exact | 279.4 | 180.8 | 225.1 | 58 | 60 |
| Caliper search | exact | 1.3 | 0.7 | 0.8 | 18 | 18 |
| Detection confidence, small model | exact | 272.6 | 0.5 | 0.8 | 47 | 47 |
| Segmentation class, small model | full | 9.5 | 1.8 | 2.1 | 48 | 48 |
| Anomaly threshold after a network | full | 183.9 | 11.5 | 12.0 | 152 | 153 |

The first answer includes reading the image and loading the model. After that a
threshold behind a model does not run the model: 12 ms against 184. Every answer
includes reading the files behind it, to see that they are the same. A pattern
search over 4096 × 3000 is the exception: it has no approximate preview, since a
smaller picture would find other poses, and it is the search itself that takes
the time. On images that fit a smaller size the approximate level gains little
below two million pixels: reducing them costs as much as a threshold.

Memory is the highest working set of a process of its own that does only this: the
program, its libraries, the picture and the model. An exact step keeps its result so that
going back costs nothing: one picture of 12 MB for each value tried at 4096 × 3000. What is
kept is limited to 512 MB for a workflow. Approximate steps keep next to nothing.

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
