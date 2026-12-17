# Tasks

Work that takes long has one lifecycle wherever it was started: in the desktop,
by `ov` or by an agent. Why: [ADR 0080](adr/0080-tasks.md).

```sh
ov tasks list parts.ovset                      # of every program that uses it
ov tasks list parts.ovset --status running
ov tasks show parts.ovset k0001
ov tasks cancel parts.ovset k0001
```

| Operation | Kind |
| --- | --- |
| Import, export, training data of a dataset | `data.import`, `data.export`, `data.prepare-training` |
| A study | `study.run` |
| An optimization | `optimization.run` |
| A training, an export, a variant | `training.run`, `training.export`, `model.variant` |
| An evaluation of a model, a choice of samples | `model.evaluate`, `samples.select` |

A task has an identity that is never given twice (`k0001`), who started it, the
program it runs in, how far it is (`done` of `of`; there is no guess of the time
left), why it waits, how it ended, and where its result is: the number of a
study, an optimization, an experiment. The result stays where it was before;
deleting records of tasks loses none.

| Status | |
| --- | --- |
| `queued` | it waits for its turn; `waits_for` says for what |
| `preparing`, `running` | |
| `waiting` | for something outside, which it names |
| `cancelling` | it was asked to stop and has not stopped yet |
| `completed`, `failed`, `cancelled` | over |
| `interrupted` | its program ended before it did |

**How many at once.** In one program and one folder two tasks run at a time,
and one per training backend. Interactive work has places of its own and is
given threads first. This is an order, not a promise of time.

**Nothing goes on after the program.** A search or a study that was interrupted
goes on from its files when it is run again; a training from a checkpoint.
Workers a program started end with it.

**Where.** Records are in `.openvision/tasks` of the dataset: at most 200 that
are over. Work that waits in a queue of its own which holds for every
program (`TaskNeeds::own_queue`, as for a training worker) says itself that it waits
and takes no place until its turn. A file there asks the program that runs a task to stop it. The folder
is machine state and does not belong in version control.

**Work of a window.** A profile (`workflow.profile`) and a recording
(`workflow.record`) of the desktop are tasks of the window: the Task Center
lists them, and the *Stop* beside the button that began them cancels the same
task. Stopped, a profile measures nothing and a recording keeps no folder; both
end `cancelled` with the code `cancelled`, and the window says *stopped*, not
that they failed.

## Interfaces

`ov_tasks::Tasks`, `tracked` for a service, `Latest` for requests of which only
the last counts; the operations `tasks`, `task` and `task_cancel` of
`ov_workbench` for the command line and MCP
([mcp.md](mcp.md#work-on-workflow-files)).
