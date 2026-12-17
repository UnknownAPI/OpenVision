//! Engineering work on workflows for an agent: the operations of
//! `ov_workbench` behind tools by what they cost. An agent may look at plans,
//! recorded runs, projects and tasks, try changes in an experiment of its
//! own and propose to take them over. Taking them over is a person's.

use ov_core::CancellationToken;
use ov_data::Watch;
use ov_eval::service::PathUse;
use ov_workbench::{OPERATIONS, Request, Workbench};
use serde_json::{Value, json};

use crate::config::Permission;
use crate::data::bounded;
use crate::error::ToolError;
use crate::service::{AgentService, Args, ToolOutput, optional_string, result};
use crate::tools::{ToolSpec, object, spec};

pub(crate) fn tools() -> Vec<ToolSpec> {
    let asked = object(
        json!({
            "request": {"type": "object", "description": "`{\"op\": …}` with the operation's fields; `workbench_operations` lists them with examples. Paths lie under a root.", "properties": {"op": {"type": "string"}}, "required": ["op"]}
        }),
        &["request"],
    );
    vec![
        spec(
            "workbench_operations",
            "Operations on workflow files",
            Permission::Read,
            true,
            "Every operation for engineering work on workflow files: performance, recorded runs, previews, experiments, comparisons, the files of a project, tasks. For each its name, what it does, an example request and the tool that carries it out (`workbench_ask`, `workbench_run`, `workbench_write`, or `person`: only a person can). With `op`: that one, with its complete request schema (derived from the type that reads it: fields, which are required, variants, allowed values, bounds and defaults). Read it before a first request of an operation.",
            object(
                json!({"op": {"type": "string"}, "form": {"type": "string", "enum": ["full", "portable"], "description": "With `op`: `portable` gives the schema without references, `oneOf` or `const`, for clients that accept less of JSON Schema; it accepts the same requests."}}),
                &[],
            ),
        ),
        spec(
            "workbench_ask",
            "Look at plans, recorded runs, experiments, projects, tasks",
            Permission::Read,
            true,
            "Carries out an operation that runs and changes nothing: the execution plan of a workflow (`plan`), what a node waits for and what it may change (`dependencies`), a recorded run and its events in pages (`recording`, `events`, `moment`), two recordings or two workflows compared, an experiment and what of it could be taken over (`experiment`, `experiment_compare`, `experiment_promotion` with the patch to propose), files of a project and who uses them, tasks and how far they are. What `impact` lists is what the structure can reach, not what will change.",
            asked.clone(),
        ),
        spec(
            "workbench_run",
            "Measure, preview, repeat",
            Permission::Run,
            false,
            "Carries out an operation that runs a workflow and writes nothing: `profile` (where time and memory went; compare only numbers of one machine and an optimized build), `reuse` (which results are used again and why others are not), `preview` (what changes would do without making them; an approximate one is no measurement), `repeat` (a recorded run again, without effects). Every run is bounded by the limits of this server.",
            asked.clone(),
        ),
        spec(
            "workbench_write",
            "Record runs, work on experiments, stop tasks",
            Permission::Write,
            false,
            "Carries out an operation that writes files of its own: `record` (a run in a new folder), `experiment_create`, `experiment_change` (edit commands and values), `experiment_run` (without effects), `preview` with `to`, and `task_cancel`. None of them changes the workflow: `experiment_promotion` gives the patch to propose, and a person takes it over.",
            asked,
        ),
    ]
}

fn tool_for(request: &Request) -> Option<(&'static str, Permission)> {
    use ov_eval::service::Needs;
    if request.person_only() {
        return None;
    }
    Some(match (request, request.needs()) {
        (_, Needs::Read) => ("workbench_ask", Permission::Read),
        (_, Needs::Run) => ("workbench_run", Permission::Run),
        (_, Needs::Write) => ("workbench_write", Permission::Write),
    })
}

impl AgentService {
    /// A tool for work on workflow files, or `None` when `name` is not one.
    pub(crate) fn workbench_tool(
        &mut self,
        name: &str,
        args: &Args,
        cancel: Option<CancellationToken>,
    ) -> Option<Result<ToolOutput, ToolError>> {
        let cancel = cancel.unwrap_or_default();
        let answer = match name {
            "workbench_operations" => operations(args),
            "workbench_ask" | "workbench_run" | "workbench_write" => {
                self.workbench_ask(name, args, &cancel)
            }
            _ => return None,
        };
        Some(answer.map(|json| ToolOutput {
            json,
            images: Vec::new(),
        }))
    }

    fn workbench_ask(
        &mut self,
        tool: &str,
        args: &Args,
        cancel: &CancellationToken,
    ) -> Result<Value, ToolError> {
        let asked = args.get("request").cloned().unwrap_or(Value::Null);
        let mut request: Request = crate::schema::parse(asked, "workbench_operations")?;
        let op = request.name();
        let Some((right, permission)) = tool_for(&request) else {
            return Err(ToolError::new(
                "person-required",
                format!("only a person decides `{op}`: in the desktop or with `ov experiment`"),
            ));
        };
        self.config.require(permission, op)?;
        if right != tool {
            return Err(ToolError::new(
                "wrong-tool",
                format!("`{op}` as asked here is for `{right}`"),
            ));
        }
        for (what, path) in request.paths() {
            let place = match what {
                PathUse::Read => self.config.existing(path)?,
                PathUse::Write => self.config.writable(path)?,
            };
            *path = place.to_string_lossy().into_owned();
        }
        let watch = Watch {
            cancel,
            progress: &|_, _| {},
        };
        let bench = Workbench::new(self.registry.clone())
            .limited(self.config.run_budget())
            .with_resources(Self::resources())
            .confined(self.config.roots.clone())
            .for_agent();
        let answer = bench.ask(request, &watch)?;
        bounded(tool, op, &answer, permission >= Permission::Write)
    }
}

fn operations(args: &Args) -> Result<Value, ToolError> {
    let wanted = optional_string(args, "op")?;
    let mut all = Vec::new();
    for o in OPERATIONS {
        if wanted.is_some_and(|w| w != o.name) {
            continue;
        }
        let example: Value = serde_json::from_str(o.example).unwrap_or_default();
        let request = serde_json::from_value::<Request>(example.clone());
        let tool = request.map_or(Some("workbench_ask"), |r| tool_for(&r).map(|t| t.0));
        all.push(json!({
            "op": o.name, "about": o.about, "example": example, "tool": tool.unwrap_or("person"),
        }));
    }
    // One operation: with its complete request schema, derived from the
    // type that reads it.
    if let (Some(op), [entry]) = (wanted, all.as_mut_slice()) {
        entry["schema"] = crate::schema::shaped(
            crate::schema::operation(&crate::schema::full::<Request>(), "op", op),
            args,
        )?;
    }
    if all.is_empty() {
        return Err(ToolError::new(
            "not-found",
            format!("there is no operation `{}`", wanted.unwrap_or_default()),
        ));
    }
    Ok(result("workbench_operations", json!({ "operations": all })))
}
