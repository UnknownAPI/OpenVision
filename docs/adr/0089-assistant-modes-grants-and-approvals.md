# ADR 0089: modes, grants and approvals enforced by the backend

Status: proposed (M9.5, awaiting the owner's review of the specification)

## Context

The MCP server's permissions are a profile fixed when it starts; there is no
approval during a call and no audit (agent-permissions.md). An embedded assistant
needs finer control that a person changes while working, and must not be steerable
by text in its prompt or in the data it reads.

## Alternatives

- **Rules in the system prompt**: a model follows them most of the time; injected
  text or a mistake breaks them. Not a permission.
- **Confirmation in the frontend only**: the backend would still accept the call.
- **One profile per conversation, fixed**: safe but forces a new conversation for
  every step from suggesting to applying.

## Decision

- A conversation has a mode (read and explain, suggest, interactive engineering,
  experiment), set by the person. The mode maps to a grant that `ov-agent` checks for
  every call; the permission matrix of tools by mode is a table with a test.
- An operation that needs consent creates an approval request in the backend bound to
  the operation, the hash of its arguments, the revision and an expiry; the task waits.
  Only a window command, which no tool can call, grants it. A granted approval covers
  one call.
- Person-only operations are refused by the services whatever the mode.
- Budgets of experiment mode (operations, wall time, tasks, tokens, cost where
  reported) are counted by the backend.
- Every consequential call is recorded in the conversation's audit with its id;
  the same id is not executed twice.
- External MCP clients keep profiles; the same tables decide what a profile allows.

## Consequences

- Prompts carry the rules for the model's benefit only; nothing depends on them.
- The audit makes an assistant's work reviewable after the fact, which the MCP server
  could not offer before.

## Open questions

- Whether MCP clients should get approvals too (an MCP elicitation); not required in
  M9.5.
