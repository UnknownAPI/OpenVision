# Contributing

OpenVision is at an early stage; the architecture is still being proven.
Contributions are welcome, particularly ones that exercise the extension
contracts.

## Before you start

1. Read [docs/architecture.md](docs/architecture.md) and the relevant ADRs.
2. Check [docs/roadmap.md](docs/roadmap.md) for the current milestone.
3. For anything that changes a public contract (`ov-core`, the workflow file
   format, CLI output), open an issue first and expect to write an ADR.

## Requirements for a change

- `cargo fmt --all` leaves no diff.
- `cargo clippy --workspace --all-targets -- -D warnings` is clean.
- `cargo test --workspace` passes.
- New behaviour has automated tests; bug fixes have a regression test.
- No `unsafe`. No `unwrap`/`expect` outside tests.
- Documentation and the roadmap status are updated in the same change.
- New dependencies are justified in the change description and have an
  Apache-2.0-compatible licence.

## Adding a node

New general-purpose nodes belong in `crates/ov-std` or in a separate
extension crate — never in `ov-core` or `ov-engine`. See
[docs/extension-sdk.md](docs/extension-sdk.md).

## Licence

By contributing you agree that your contribution is licensed under the
Apache License 2.0.
