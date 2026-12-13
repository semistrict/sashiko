+++
title = "CladeFS General Maintainer Policies"
paths = ["*"]
symbols = []
+++

## Build, Submodules & Repository Hygiene

- **Bazel only:** CladeFS builds, tests, and lints exclusively via `bazel`
  (`bazel build`, `bazel test`, `bazel run`, `bazel build --config=clippy-cladefs`).
  Flag any script, doc, or CI change that introduces raw `cargo build`,
  `cargo test`, `cargo nextest`, `cargo clippy`, or `cargo run` commands.
- **Bazel / Cargo / Proto sync:** Whenever a crate, binary, test, or dependency
  is added or moved, verify `Cargo.toml`/`Cargo.lock`, `BUILD.bazel`, and
  `MODULE.bazel` (`_MEMBER_MANIFESTS`) stay in sync, and Go `.pb.go` files
  match `.proto` definitions (board 16464).
- **Crate naming:** New crates under `crates/` must use lowercase underscores
  matching their Rust module name (`bucket_cell`, `local_cell`), never hyphens
  (only the 3 legacy crates in `scripts/tests/test_crate_names.py` are exempt).
- **Never accidentally revert `vendor/firecracker`:** Flag any unrelated change
  to the `vendor/firecracker` gitlink unless the commit intentionally updates
  the Firecracker series (and updates `.gitmodules` / `vendor/firecracker.rewrites`).

## Error Handling & Single-Budget Discipline

- **No silent fallbacks (`High`):** Flag any `Err(_)` arm that carries on,
  `.ok()`, `let _ =`, `if let Ok(..)` with no `else`, or `let Ok(..) = ... else`
  returning a default value or falling back to a costlier path without an
  explicit, truthful justifying comment (boards 6908, 16113, 16166, 16203,
  TASK-350). Only "not found" is an answer; an I/O or decode error is not.
- **All daemon storage goes through `host_fs::Fs` (`High`):** Flag raw
  `std::fs` calls on daemon persistent or cache storage paths so `host_fs::crash`
  and `fault_injection` cover them automatically.
- **Never weaken tests or bend tests around bugs (`High`):** Flag removed
  assertions, loosened bounds, lowered seed/case counts, ignored tests, or
  inputs crafted to avoid triggering a bug unless a `Weakens-tests:` trailer
  or a cited board task explains it.
- **No trivial unit tests (`Low`):** Do not ask for unit tests that merely
  restate code or duplicate what MadSim/e2e tests already cover; unit tests
  belong on pure edge cases, parser malformed inputs, or specific interleavings.
- **Check `dead-ends/` and `CONTEXT.md`:** Flag changes that repeat a
  documented dead end in `dead-ends/` without explaining what changed, or
  introduce ambiguous terminology banned by `CONTEXT.md`.
