# ADR 0088: model providers, credentials and what leaves the computer

Status: proposed (M9.5, awaiting the owner's review of the specification)

## Context

The assistant needs language models from several vendors and from local servers,
while the platform must work fully without one (invariant 10), must not depend on a
vendor, must keep keys out of every file and must not send engineering data out
without a person's consent.

## Alternatives

- **One vendor's SDK**: fast to build, but a dependency on one vendor in the core.
- **Only OpenAI-compatible endpoints**: covers many local servers, but Anthropic
  and Gemini differ in tools, images and streaming; pretending they are compatible
  hides capabilities.
- **`curl` as a subprocess** (as ADR 0086 does for downloads): streaming
  server-sent events and cancellation through a subprocess are fragile, and a key
  would appear on a command line.
- **Keys in a configuration file or environment variable**: easy, and the most
  common way keys leak into projects, logs and screenshots.

## Decision

- `ov-assistant` defines `ModelProvider`: discovery, declared capabilities
  (unknown is a state), streaming events, tool calls and results, image parts,
  cancellation, usage, normalized errors, bounded retries of model requests only.
- Adapters are separate crates behind features of the applications: OpenAI-compatible,
  Anthropic, Gemini, and a deterministic mock for tests. HTTP (`reqwest` with
  `rustls`) appears only in them. No model id is hard-coded.
- Keys are stored in the platform's credential store (`keyring`) under a name; a
  configuration names the credential, never holds it.
- Every provider configuration has a transfer class, local (loopback endpoint) or
  remote. A local provider contacts no other host. For a remote one, each kind of
  data needs a person's consent the first time in a conversation, and the window lists
  what was sent. Nothing is sent at startup.
- A failure is reported; no provider or model is ever substituted.

## Consequences

- Three new dependencies (`reqwest`, `rustls` through it, `keyring`), recorded in
  docs/development.md; none in the core crates.
- Providers become extensions of their own only with dynamic loading (M11); the
  interface does not change then.
- Tests use recorded exchanges and the mock; CI needs no key.

## Open questions

- The spending limit for real runs (provider decided on 2026-12-17: OpenRouter,
  through the OpenAI-compatible adapter).
