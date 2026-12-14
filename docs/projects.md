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
`Session::changes` in `ov-session`; the operations `project`, `project_rename`, `usage`, `compare_workflows` and `dependencies` of
`ov_workbench` for the command line and MCP
([mcp.md](mcp.md#work-on-workflow-files)).
