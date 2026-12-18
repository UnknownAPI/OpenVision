//! Optimizations for an agent: the operations of `ov_optimize::service`
//! behind tools by what they cost. An agent may look, write a search down
//! and record a choice with its reason. A search itself uses the computer
//! for long and needs the same permission as a training. Nothing here
//! changes a workflow: what comes of a choice is a patch.

use std::path::PathBuf;

use ov_core::CancellationToken;
use ov_data::{Author, Watch};
use ov_eval::service::PathUse;
use ov_optimize::service::{OPERATIONS, Request, ask};
use serde_json::{Value, json};

use crate::config::Permission;
use crate::data::bounded;
use crate::error::ToolError;
use crate::service::{AgentService, Args, ToolOutput, optional_string, result, string};
use crate::tools::{ToolSpec, object, spec};

pub(crate) fn tools() -> Vec<ToolSpec> {
    let asked = object(
        json!({
            "dataset": {"type": "string", "description": "The folder of the dataset, or its `dataset.ovset.json`, under a root. Not needed for `strategies` and `adjustable`."},
            "request": {"type": "object", "description": "`{\"op\": …}` with the operation's fields; `optimize_operations` lists them with examples.", "properties": {"op": {"type": "string"}}, "required": ["op"]}
        }),
        &["request"],
    );
    vec![
        spec(
            "optimize_operations",
            "Operations on optimizations",
            Permission::Read,
            true,
            "Every operation that looks for better settings of a workflow: its name, what it does, an example request and the tool that carries it out (`optimize_ask`, `optimize_configure`, `optimize_execute`, or `person`: only a person can). With `op`: that one, with its complete request schema (derived from the type that reads it: fields, which are required, variants, allowed values, bounds and defaults). Read it before a first request of an operation.",
            object(
                json!({"op": {"type": "string"}, "form": {"type": "string", "enum": ["full", "portable"], "description": "With `op`: `portable` gives the schema without references, `oneOf` or `const`, for clients that accept less of JSON Schema; it accepts the same requests."}}),
                &[],
            ),
        ),
        spec(
            "optimize_ask",
            "Ask about optimizations",
            Permission::Read,
            true,
            "Carries out an operation that changes nothing: which searches there are, which settings of a workflow could be varied (`adjustable`), optimizations with state and budget, trials with settings, results and reasons, samples of a trial, the trade-off with how sure it is (`analyze`), two trials sample by sample. The best trial of a search is not shown to be the best in production.",
            asked.clone(),
        ),
        spec(
            "optimize_configure",
            "Propose an optimization or a choice",
            Permission::Write,
            false,
            "Carries out an operation that writes and does not search: `create` without `run`, `extend`, `stop`, `select` (records a choice with its reason as an agent's and answers with the patch; the workflow stays as it is), `evaluate` (a chosen trial on samples the search did not see; stores a study). A search on samples of a locked partition is refused.",
            asked.clone(),
        ),
        spec(
            "optimize_execute",
            "Search",
            Permission::Train,
            false,
            "Uses the computer for minutes to hours: `run`, and `create` with `run`. Waits until the budget is used; cancelling keeps every trial and the next `run` goes on. Nodes that act on something outside are refused during a search. It is offered only when the person who started this server allowed long computations (`--allow-training`).",
            asked,
        ),
    ]
}

fn tool_for(request: &Request) -> Option<(&'static str, Permission)> {
    use ov_eval::service::Needs;
    Some(match (request, request.needs()) {
        (Request::Delete { .. }, _) => return None,
        (Request::Evaluate { .. }, _) => ("optimize_configure", Permission::Write),
        (_, Needs::Read) => ("optimize_ask", Permission::Read),
        (_, Needs::Write) => ("optimize_configure", Permission::Write),
        (_, Needs::Run) => ("optimize_execute", Permission::Train),
    })
}

impl AgentService {
    /// A tool for optimizations, or `None` when `name` is not one.
    pub(crate) fn optimize_tool(
        &mut self,
        name: &str,
        args: &Args,
        cancel: Option<CancellationToken>,
    ) -> Option<Result<ToolOutput, ToolError>> {
        let cancel = cancel.unwrap_or_default();
        let answer = match name {
            "optimize_operations" => operations(args),
            "optimize_ask" | "optimize_configure" | "optimize_execute" => {
                self.optimize_ask(name, args, &cancel)
            }
            _ => return None,
        };
        Some(answer.map(|json| ToolOutput {
            json,
            images: Vec::new(),
        }))
    }

    fn optimize_ask(
        &mut self,
        tool: &str,
        args: &Args,
        cancel: &CancellationToken,
    ) -> Result<Value, ToolError> {
        let asked = args.get("request").cloned().unwrap_or(Value::Null);
        let mut request: Request = crate::schema::parse(asked, "optimize_operations")?;
        let op = request.name();
        let Some((right, permission)) = tool_for(&request) else {
            return Err(ToolError::new(
                "person-required",
                format!("only a person decides `{op}`: in the desktop or with `ov optimize`"),
            ));
        };
        self.config.require(permission, op)?;
        if right != tool {
            return Err(ToolError::new(
                "wrong-tool",
                format!("`{op}` as asked here is for `{right}`"),
            ));
        }
        let dataset = match &request {
            Request::Strategies {} | Request::Adjustable { .. } => PathBuf::new(),
            _ => self.config.existing(string(args, "dataset")?)?,
        };
        for (what, path) in request.paths() {
            let place = match what {
                PathUse::Read => self.config.existing(path)?,
                PathUse::Write => self.config.writable(path)?,
            };
            *path = place.to_string_lossy().into_owned();
        }
        let by = Author {
            name: "agent (MCP)".into(),
            agent: true,
        };
        let watch = Watch {
            cancel,
            progress: &|_, _| {},
        };
        let desk = self.desk();
        let answer = ask(desk, &dataset, request, &by, &watch)?;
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
        let tool = request.map_or(Some("optimize_ask"), |r| tool_for(&r).map(|t| t.0));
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
    Ok(result("optimize_operations", json!({ "operations": all })))
}
