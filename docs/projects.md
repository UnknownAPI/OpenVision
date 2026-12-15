# Projects: files, uses, comparison

A project is a folder. OpenVision keeps no list of its files beside them: the
index is made from the files and made again when they change.

```sh
ov project find .                              # everything that means something here
ov project find . crack --category workflow
ov project find . --problems                   # exit 1 if a file has problems
ov project usage . models/part.ovmodel.json
ov compare old.ovflow.json new.ovflow.json
ov dependencies part.ovflow.json threshold
```

**The index** has workflows, resources (models, patterns, calibrations,
tensors), datasets, test suites, evidence (studies, optimizations, trainings),
images and other documents, with their names, hashes, what they refer to and
what is wrong with them: a file that cannot be read, or a reference to one that
is not there. Hidden folders and links are not followed. What has the same size
and time as before is not read again.

**Usage** lists the files that name a file, with the node or key that does, and
`may_concern`: those, and what uses them in turn.

**Renaming or moving** a file changes every file that names it, so that nothing is
lost:

```sh
ov project rename . models/part.ovmodel.json models/line2.ovmodel.json --preview
ov project rename . models/part.ovmodel.json models/line2.ovmodel.json
```

The first says which files would change and what speaks against it; the second does it,
all or nothing. Only the text of the references changes, also in layouts. Studies, runs
and other evidence keep the old name: they say what was. It is refused for another
ending, a name that is taken, a file fixed by its content in a version, and a folder too
large to be read completely. In the window: the details of a file in the Project
Explorer (F2); a file open with unsaved changes stops it.

**What does not come along.** A reference that is a full path, or leads out of the folder, has
`outside`: where the folder is copied to, it is not found. The Project Explorer lists the files
that have one. OpenVision copies nothing by itself.

**New** in the Project Explorer (the plus beside the name) makes a workflow or a dataset in the
folder, under a name that is not taken.

**Moving by dragging.** A file of the Project Explorer dragged onto a folder (or onto the name
of the project, for its top) moves there exactly as *Rename or move* does: one
`project_rename`, everything that names it changed with it, all or nothing. The hand says
where it goes before it is let go; what is refused (a reference that cannot change, a file
that is there, an open workflow with unsaved changes) leaves the file where it is and says
why. By the keyboard: F2 and a name with its folder (`images/part.png`). Nothing leaves the
project: a name with `..`, a drive or a leading `/` is refused (`invalid-name`).

## Identity

What a project is called stands in `openvision.project.json` at the root of its folder:

```json
{
  "format": "openvision.project",
  "format_version": 1,
  "name": "Station A",
  "description": "Brackets after pressing",
  "created": "2026-12-15T10:00:00.000Z",
  "template": "openvision.example.part-check"
}
```

It is semantic and versioned like a workflow file: a newer `format_version` is refused
(`newer-format`) and never overwritten, it is written whole (`ov_engine::write_replacing`),
and it holds nothing of a machine or a window, so it can be committed. `template` says what
the project was made from. The file is the project's title, not one of its files: the index
leaves it out. Opening a folder writes nothing into it: until a person names the project (or
it was made from a template) it is called after its folder;
the name of the Project Explorer and the window title are the project's name, and a press
on that name changes name and description.

Operations: `project_identity` (null when there is none), `project_describe` (creates or
changes; only what is given), both of `ov_workbench`.

## Templates

`project_templates` lists what a new project can be made from: an empty project, and every
example of the learning content (`LearningKind::Example`) that brings all its files along;
an example that needs a download (`obtain`) is no template. `project_create` copies its files
into a folder that does not exist yet or is empty (`folder-not-empty` otherwise) and writes
the identity with the template's id; when it fails nothing is left. The files are ordinary:
the workflow, its pictures, its tests and dataset, editable like any other, and `ov test`
runs on them. Templates come from extensions in the same way as the rest of the learning
content. In the window: *New project…* (file menu, command palette, Project Explorer) asks
for a template and a name, then for the folder the project's own folder is made in.

## Pretrained models

The optional pretrained models of `fixtures/pretrained/manifest.json` (built into
`ov-workbench`) can be fetched from the window: Resources, *More*, *Download pretrained
model…*. Nothing is fetched by itself. A person chooses one model and is shown its licence
(with notes), its source, its size and the SHA-256 of every file before *Download*; the
request repeats the licence that was shown (`licence-not-confirmed` otherwise). Every file is
checked against its pinned size and SHA-256 before it is kept; one that differs is deleted
and the download refused (`integrity-mismatch`). An archive is unpacked with the installed
`tar` (as `fetch.mjs` does) and its model checked against `model_sha256`. Files come through
the installed `curl` (https or http only; `file://` sources are read directly), so OpenVision
links no network library. The models go to `pretrained/<id>` in the project.

Operations: `downloads` (the offers; fetches nothing) and `download`. `OV_PRETRAINED_MANIFEST`
names another manifest for the window; the end-to-end scenario `window.mjs` serves its own
from a local folder, so no test downloads from the internet.

## Comparing two workflows

`ov compare` compares by meaning, not by text: nodes, ports, values,
connections, variables, interface and functions by their identifiers. The order
of keys and the layout are no difference; if only the layout differs,
`layout_only` says so. Exit code 1 if the meaning differs.

`impact` follows connections, orders, variables and calls from the changes to
nodes, functions, outputs and the files nodes load. **It says what could be
different, not what is.** Whether results differ only running both shows:

- on one image, an [experiment](experiments.md);
- on a dataset, two studies and their comparison
  ([evaluation.md](evaluation.md)).

**In the window** the *Workflow* panel ends with what was changed since the file was
read or written, or against another file (*Compare with…* in the file menu). Each change
has its two sides and leads to its node, which is marked on the graph. One change can be
taken back by itself where the result would still be a workflow; that is an ordinary
change with its own undo step. If another program changed the file, *What differs* shows
it before one decides. `Session::changes` makes the list and the command that takes each
back.

## Comparing two resources

`ov compare old.ovpattern.json new.ovpattern.json` reads and checks both files
completely and compares them: as their format says, if it says something
(`ResourceCodec::compare`: which tolerance accepts more parts), or else by what
their summaries show. `by_format` tells which. Equal summaries do not prove
equal values; the checksums do.

## Interfaces

`ProjectIndex` (with `plan_rename` and `rename`), `compare_workflows`, `impact` and
`Session::changes` in `ov-session`; the operations `project`, `project_rename`, `usage`,
`project_identity`, `project_describe`, `project_templates`, `project_create`, `downloads`,
`download`, `compare_workflows` and `dependencies` of
`ov_workbench` for the command line and MCP
([mcp.md](mcp.md#work-on-workflow-files)).
