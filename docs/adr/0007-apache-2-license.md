# ADR 0007 — Apache-2.0 licence

Status: accepted as a working assumption (2026-12-08)

## Context

The project is to be open source and usable in commercial industrial
settings, including with proprietary extensions and device SDKs.

## Alternatives

1. MIT — permissive, no patent grant.
2. Apache-2.0 — permissive, explicit patent grant.
3. MPL-2.0 / LGPL — file- or library-level copyleft.
4. GPL / AGPL — strong copyleft; would prevent proprietary extensions.

## Decision

Apache-2.0 for all code in this repository. Dependencies must be compatible
with it.

## Consequences

- Proprietary extensions and integrations are permitted.
- All current dependencies offer MIT or Apache-2.0 terms (see
  `docs/development.md`).

## Open questions

- OpenCV (Apache-2.0 since 4.5) and its Rust bindings must be reviewed when
  the OpenCV extension is started, including the licences of optional
  modules.
- Vendor camera SDKs usually have restrictive licences; such integrations
  will have to live in separately distributed extensions.
- Whether contributions need a DCO or CLA.
