# Recorded runs

A recording keeps what happened in one run so that it can be looked at later,
on another computer too, without running anything: the workflow, its values,
the files it read with their hashes, versions, every event, and the values
nodes made. Why it is made this way: [ADR 0078](adr/0078-recordings.md).

```sh
ov record run part.ovflow.json recordings/a-part -i image_path=a.png --images
ov record show recordings/a-part              # what it was and its first failure
ov record events recordings/a-part --status failed
ov record at recordings/a-part 'each[2]/positive'
ov record again recordings/a-part             # exit 1 if values differ
ov record compare recordings/a-part recordings/b-part
```

`ov record run` is an ordinary run, effects included. It writes a new folder
and never replaces one. The folder holds `recording.json` (format
`openvision.recording`, version 1) and one file per distinct image.

## What is kept

| | Default | |
| --- | --- | --- |
| Values | of all nodes | `--keep around-failures` or `none`; `--node` for some nodes |
| Pixels | no, only what an image is and its identity | `--images` |
| Size | a budget in bytes | `--max-mib` |
| Events | a budget in events; failures are kept first, by the limits of the trace ([tracing.md](tracing.md)) | |

What a budget left out is counted (`left_out`) and named at the value itself.
Values that are no images and have no literal form (a loaded model, a tensor)
become descriptions in a saved recording.

## Finding the moment

Every event has a path: `each[2]/positive` is the node `positive` in the third
iteration of `each`. `events` finds events by path, node, function, status,
iteration and depth, in pages, so a trace of thousands of events need not be
read to find one failed component. `at` shows one event with the runs around
it, the values of its graph that were there, and the nodes whose values were
not kept. Without an event it shows the first failure.

This is looking at evidence. It is not execution in reverse: what was not kept
is said to be missing and not worked out again.

## Running it again

`again` runs the recorded workflow with the recorded values, with effects
refused, and lists the values that came out differently. It reads files in the
nearest folder above the recording that has all the files the run read. A
difference has a cause outside the workflow: a changed file, another version, a
node that is not deterministic.

## Interfaces

`ov_engine::Recording` and `RecordingPolicy`; `RunRequest::record` in a
session; the operations `record`, `recording`, `events`, `moment`, `repeat` and
`compare_recordings` of `ov_workbench` for the command line and MCP
([mcp.md](mcp.md#work-on-workflow-files)).

Recordings may hold images of real parts. They are ordinary files: nothing
uploads them, and nothing deletes them.
