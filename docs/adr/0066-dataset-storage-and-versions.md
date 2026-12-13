# ADR 0066 — Dataset storage and versions

Status: accepted (M8-A to M8-C, M8-H).

## Context

A number about an inspection is worth as much as the data it was computed on.
Two people who say "the test set" must mean the same files, also a year
later. The `*.ovdata.json` manifest of Milestone 5 is a list that can be
edited at any time; it has no versions, no annotations and no ground truth
besides one label. Images are large, change rarely and must not be copied for
every version.

## Alternatives

1. **Extend `*.ovdata.json`.** One JSON file for everything is rewritten at
   each change and grows with every annotation. Batch runs still use it; it
   can be imported and exported.
2. **An embedded database** (SQLite). Fast queries, but a native library, a
   binary file no version control compares, and immutability only by promise.
3. **Git or DVC.** Another program to install, and no notion of a sample.
4. **A folder of content-addressed objects and a journal** (chosen).

## Decision

**A dataset is a folder.** `objects/` holds images, sample shards and
manifests, each under its SHA-256. `versions/v0001.json` names a manifest.
The draft is a base and `draft/journal.jsonl`, to which every change is
appended. `cache/` can be deleted.

**Frozen means frozen.** A version names its manifest by checksum, the
manifest its shards and header, and those their images. Changing anything
changes a name. `verify` reads every file again; an object that does not fit
its name is `resource-corrupted` and is not returned.

**Versions share what is the same.** Samples are stored in shards of 512 by
number. A new version writes the shards that changed and no image. A change
of one sample in 100 000 rewrites one shard.

**A change is one line.** It is written before it is visible. Half a line
left by a crash is no change. A batch is one line, so it happens completely
or not at all. Undo and redo are lines as well: the journal only grows, and
says who did what.

**Identities are numbers given once**: `s000001` for samples, `a000001` for
annotations. They are never reused and survive export and import as a
package.

**Images are stored or linked.** A linked image stays where it is and is
known by its checksum: when the file changes, reading it is
`resource-changed`, and the version does not silently mean another picture.

**The index is a projection.** Queries read rows made from the shards, kept
in memory and in `cache/`, not the samples themselves. It is made again when
it is missing or of an older layout.

**One writer.** A lock file and the revision guard the draft. Another program
that changed it is noticed (`externally-changed`) and not overwritten.

**Partitions belong to the dataset** with a role (training, validation, test,
calibration, reference) and a record of their uses. A locked one refuses
changes of its samples and every use for training and tuning. Unlocking needs
a person and a reason, and stays on record.

**The place of the objects is a contribution** (`DataContribution::storage`),
so that a company's own store can be used. Only the folder is built in.

## Consequences

- Text files that can be read without OpenVision, and folders that can be
  copied.
- Opening reads every row once. Measured at 100 000 samples: about three
  seconds without the index, 0.4 with it
  ([benchmark-results.md](../benchmark-results.md)).
- Memory grows with the number of samples, about 20 kB each while a study is
  evaluated. Nothing above 100 000 was measured and nothing is claimed.
- A dataset on a network drive has the guarantees of that drive's file
  operations.
- The lock and the rules against use of test data help people who mean well.
  Somebody who can write the files can change them.

## Open questions

- Several people at once: merging two drafts is not possible; a branch
  continues from a version.
- Removing objects no version needs. Nothing is collected today.
