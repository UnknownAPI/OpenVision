# Performance measurements

How long OpenVision takes, measured so that two builds can be compared.

```sh
cd examples/performance
node measure.mjs <name> before=path/to/ov after=path/to/other/ov
node measure.mjs try label=path/to/ov --rounds 1 --iterations 5 --only "PCB"
```

`workloads.mjs` lists the workflows: the examples of this repository, generated
ones (many components, long chains, independent branches) and trained or
pretrained models on real pictures. What needs a file that is not there is left
out, and the result says so. Generated pictures and workflows are written to
`cache/`, which is not committed.

## What a number means

- A **round** is one process that runs a workload 3 times without counting and
  then 15 times; its value is the median of the 15. There are 7 rounds per
  build, and the builds take turns within a round, so that a computer that gets
  slower does so for all of them.
- The **number** of a build is the median of its rounds. A difference is only
  called one when a Mann-Whitney test over the rounds gives p < 0.05.
- `cold_process_ms` is the first run of a new process, with loading the workflow
  and the models.
- Every single measurement is in the result file, with the processor, the
  memory, the version and the commit.

`equal.mjs` is the other half: whether two builds give the same, value by value,
without any tolerance. A faster build that fails it is not faster.

Only release builds with the same features are compared, with nothing else
running that needs the processor.

## Results

| File | What was compared |
| --- | --- |
| `results/baseline.json` | M8.5 with itself, before any change of M9 |
| `results/m9.json` | M8.5 with M9, every workload |
| `results/memory.json` | `memory.mjs`: the most memory the process held, M8.5 with M9 |
| `results/stages.json` | `stages.mjs`: the trained board inspection, stage by stage, with one thread; with and without diagnostics |
| `results/parallel.json` | `parallel.mjs`: 1 to 16 threads: the same report?, time, memory, how soon a run stops at its limit |
| `results/incremental.json` | `incremental.mjs`: what runs again after a threshold, a statistic, a model or a calibration changed, compared with a fresh run each time |
| `results/previews.json` | `previews.mjs`: how long a preview takes after a setting was moved ([performance.md](../../docs/performance.md#previews)) |

Comparing a build with itself shows what the method cannot tell apart. In 22
workloads it called one difference real (1 %, p = 0.004) that cannot be. With
22 questions at p < 0.05 about one such answer is expected, so a change of one or
two percent in a single workload is no evidence of anything. Three workloads with
models vary more than that from round to round (the marking of a board by 14 %
between two equal builds).
