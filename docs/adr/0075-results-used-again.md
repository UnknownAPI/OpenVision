# ADR 0075 — Results that are used again

Status: accepted (2026-12-13)

## Context

While somebody adjusts a threshold, the same image is loaded, filtered and
searched at every run. A study that tries a hundred parameter sets computes
the part before the parameter a hundred times. Taking an old result instead is
right only if it is the one that would have been computed, and a wrong one
cannot be told from a right one by looking.

## Alternatives

1. **Mark what changed and follow it** (dirty flags). Needs everybody who
   changes anything to say so; a forgotten place gives a wrong result. It also
   forgets: going back to an earlier value computes everything again.
2. **Compare inputs by value.** Reading images costs about what small nodes
   cost, and every value has to be kept for comparison.
3. **Keys of what a step is and is given** (chosen).

## Decision

**A step has a key**: its node type with the versions of the engine, the
extensions and the backends, its resolved types and settings (for a structured
operation everything in its subgraphs), the diagnostics asked for, and the keys
of its inputs. What a step made is known by the step's key and the port, so no
image is ever read to recognise it. Only what enters a run from outside is
keyed by content.

**Never kept**: what has effects, keeps state, or depends on something it does
not name. A failure is not kept either.

**Files are named.** A node whose result depends on files declares
`reads_files` and tells its context each file (`ExecContext::depends_on`).
What the files hold is noted with the result and compared before it is used
(`ov_core::file_key`: a fast 128-bit hash, read by several threads; it tells
files apart and is no protection against somebody who forges one). A file that was written while it was read, or within two seconds
before, is in motion: the result is not kept, since file systems tell times in
steps of up to two seconds.

**A cache has an owner and a size.** An editing session has one (512 MiB), a
study may have one; a plain run has none. The result used longest ago goes
first. Buffers shared by several results count once.

**Every step says what happened** (`NodeReport::cache`): reused, or run because
it is new here, because of which input, because the step itself changed,
because of which file, because it had to make room, or why it is never kept.

**A loop computes once what does not change in it.** This needs no cache: the
steps are found when the plan is made, run in the first iteration and their
results are given to the others.

## Consequences

- An extension that reads a file must say so, or its node is not used again.
  One that declares `deterministic` and reads a file without naming it gives
  old results. The documentation of the SDK says it, and
  `everything_in_the_catalog_is_described` cannot find it.
- Every use of a result reads the files behind it: about 10 ms for 100 MB the
  system has in memory. Size and times were compared at first (until
  2026-12-14). A file put in the place of another with the same ones then gave
  the old result, on Windows always, and for an opened model on every system.
  That was not acceptable for a model or a calibration.
- A file replaced between being read by the step and being looked at here is
  noticed by its times. On Windows a program can put those back; Linux and
  macOS note the change themselves.
- Results in memory only. Nothing is written to disk, so nothing can be
  committed, leaked or outlive a version.

## Open questions

- Keeping results between processes, with what that means for private images.

## Addition (2026-12-14): what is only tried explains nothing

A preview uses the same store and adds to it, often with a smaller picture. The
place of a step in the workflow, by which a run says why something was computed,
was the same for both: after a preview a run said that the picture had changed,
although only the threshold had. A run marked `RunOptions::tentative` now has
places of its own. What is reused is the same as before.
