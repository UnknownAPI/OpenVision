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

## Comparing two resources

`ov compare old.ovpattern.json new.ovpattern.json` reads and checks both files
completely and compares them: as their format says, if it says something
(`ResourceCodec::compare`: which tolerance accepts more parts), or else by what
their summaries show. `by_format` tells which. Equal summaries do not prove
equal values; the checksums do.

## Interfaces

`ProjectIndex`, `compare_workflows` and `impact` in `ov-session`; the
operations `project`, `usage`, `compare_workflows` and `dependencies` of
`ov_workbench` for the command line and MCP
([mcp.md](mcp.md#work-on-workflow-files)).
