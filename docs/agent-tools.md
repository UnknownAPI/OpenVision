# Agent tools contributed by extensions

An extension can give AI agents tools of its own, beside the nodes, types and
functions it registers. The tools arrive through the same `Registrar`, are
described in the catalog, and are offered by the MCP server
([mcp.md](mcp.md)) with no extension-specific code in the server
([ADR 0026](adr/0026-mcp-server.md)).

## The contract (`ov_core::AgentToolDefinition`)

```rust
use ov_core::serde_json::json;
use ov_core::{AgentToolDefinition, Registrar};

registrar.register_agent_tool(AgentToolDefinition::new(
    "example.annulus.describe",            // id
    "Describe an annulus",                 // title
    "Checks a ring … and returns it as a workflow literal …",  // description
    json!({ "type": "object", "properties": { … }, "required": [ … ] }),  // input schema
    |args| { /* arguments → Ok(result) or Err(message) */ },
));
```

| Part | Rule |
| --- | --- |
| `id` | Lowercase words (`a–z`, `0–9`, `_`) separated by dots. It starts with the first segment of the registering extension's id: extension `example.spatial` registers `example.…`. Stable, like every identifier (invariant 4). |
| `title`, `description` | Required. The description says what the tool does and what it reads. `everything_in_the_catalog_is_described` fails without them. |
| `input_schema` | A JSON Schema whose `type` is `"object"`. Clients validate against it; the tool must still check its arguments itself, because the server passes them on unvalidated. |
| handler | `Fn(&serde_json::Value) -> Result<serde_json::Value, String>`, `Send + Sync`. |

A definition that breaks these rules makes the extension fail to load with
`RegistryError::InvalidAgentTool`, as a duplicate id does.

`ov-core` re-exports `serde_json` (`ov_core::serde_json`), so an extension
needs no dependency beyond `ov-core`.

### What a tool may do

A tool is **pure**. It sees only its arguments and returns a value. It gets no
session, workflow, image, file or resource, and the server gives it nothing
else. This is why every agent tool needs only the `read` permission
([agent-permissions.md](agent-permissions.md)), whatever its extension does
elsewhere. A tool that wants to change a workflow returns something the agent
then applies through `edit_workflow`, such as a literal or a list of edit
commands. The change then passes the same validation, revision check and
undo history as any other.

Calls are contained:

- a panic in the handler becomes an error (`catch_unwind`; see
  [ADR 0017](adr/0017-panic-containment.md));
- a result larger than `MAX_AGENT_TOOL_RESULT` (1 MiB of JSON) is an error;
- an `Err(message)` reaches the agent as `code: agent-tool-failed` with the
  message.

A tool is not interrupted while it runs. Like every extension code, it runs in
the server's process and is not sandboxed.

## How agents see them

- **Catalog.** `Registry::agent_tools()` and `Catalog.agent_tools`
  (`AgentToolDescription`: id, title, description, input schema, extension).
  `ov nodes --json` lists them, as do `search_catalog` with `kind:
  "agent_tools"` and `describe` with `kind: "agent_tool"`.
- **MCP.** Each tool is an MCP tool named `ext__` followed by its id with `.`
  replaced by `__`: `example.annulus.describe` is
  `ext__example__annulus__describe`. Its description notes the extension and
  that the tool is pure. Its result is:

  ```json
  {"schema": "openvision.mcp.agent_tool", "schema_version": 1,
   "tool": "example.annulus.describe", "extension": "example.spatial", "result": { … }}
  ```

## The example

`examples/extensions/ov-ext-example` (depending on `ov-core` only) registers
`example.annulus.describe`. It checks a proposed ring against the invariant of
its type `example.annulus` (0 ≤ inner < outer, finite) and returns the
workflow literal, whether it is valid, why not, its area and the area of its
hole. A ring that breaks the rules is reported as data (`valid: false`).
Arguments that are not numbers are the tool's error. Tests:
`the_agent_tool_returns_a_checked_literal` (example extension),
`an_extension_agent_tool_is_a_tool_of_the_server` (ov-mcp service) and the
stdio test that lists it.

## Not in the contract yet

These were considered and left out until something needs them (principle 8 of
the product vision):

- **No own version.** A tool has its extension's version.
- **No output schema.** Results are free JSON that the description explains.
  An output schema can be added as an optional field without breaking
  existing tools.
- **No permission class above `read`.** Tools cannot act on anything, so
  there is nothing to classify. Tools with effects (hardware, files) need
  resources from the host and a permission class, and are planned with the
  hardware milestones.
- **No limits per tool.** Beyond the result size there are none, and no
  timeout.
- **Name collisions.** Ids that differ only in `.` against `__` (`x.a.b` and
  `x.a__b`) map to the same MCP name. The registry does not refuse this yet,
  and the server offers whichever it finds first.
- **Static linking only.** Tools arrive with the extensions compiled into the
  server (`ov_mcp::registry()`: the standard library and the example
  extension). Dynamic loading is planned with the extension isolation of
  Milestone 6.
