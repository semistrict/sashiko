# CladeFS False Positive Prevention Guide

Verify these CladeFS-specific design rules and idioms before confirming any
candidate finding so intentional behavior is never flagged while real defects
are never rationalized away.

## 1. Patterns That Are NOT Bugs in CladeFS

1. **Intentional Fail-Hard on Unsupported Direct I/O or Missing Preconditions:**
   - CladeFS intentionally fails hard (`HostDir`, part cache, `bucket_cell::direct::bypass`)
     when a filesystem cannot bypass the OS page cache (`O_DIRECT` / `F_NOCACHE`)
     or when a rename fails across filesystems (`EXDEV`). NEVER suggest adding
     a silent fallback to buffered I/O or copy-on-EXDEV.
2. **Intentional `buggify!` / `buggify::hold` / `buggify_fault!` Sites in Production Code:**
   - Production code deliberately embeds `bucket_cell::buggify!`, `buggify::hold`,
     `buggify::maybe_yield`, and `buggify::probe` at async and branch seams for
     MadSim and RewindVM fault exploration. They are zero-cost no-ops in normal
     builds. Never flag a `buggify` site as dead code, debug leftover, or a
     production bug unless its active branch violates a real safety invariant.
3. **Linux and macOS Targets Only (No Windows):**
   - CladeFS targets Linux (production hosts, Firecracker KVM, guest kernel)
     and macOS Apple Silicon (`libmachine` HVF, `cladefs_fskit`). Never report
     Windows portability issues or Unix-only syscalls (`O_DIRECT`, `F_NOCACHE`,
     `io_uring`, `ublk`, `seccomp`, `userfaultfd`, POSIX signals).
4. **Intentionally Unfrozen Formats (`libmachine`, Intra-Build Wire, Caches):**
   - `libmachine` snapshot files and `libmachine-agent` wire protocols, the
     VM-process-to-daemon intra-build wire, rebuildable caches, and diagnostics
     are explicitly unfrozen (doc-28, `AGENTS.md`): they bump versions outright
     and refuse mismatched versions by name with no dual reader or migration.
     Do NOT demand backward compatibility for them.
5. **Documented Process-Wide Statics & Justified Dropped Errors:**
   - A `static` that explicitly documents why it is process-wide (e.g. hardware
     fact, process-wide spare buffer pool, outside madsim) or a `let _ =` /
     `.ok()` with an explicit justifying comment explaining why dropping the
     error is safe (per `scripts/rust-rules.py`) is intentional—only flag it if
     the comment's invariant is actually false in code.
6. **Full Root / `CAP_SYS_ADMIN` Host Assumption:**
   - Production CladeFS hosts have root / `CAP_SYS_ADMIN` access. Only guests,
     jailed VM processes, peer network messages, untrusted disk/bucket bytes
     before MAC verification, and attacker-controlled SQL are untrusted.
7. **No Linux DCO `Signed-off-by` Trailer Required:**
   - CladeFS commits do not use `Signed-off-by:` trailers. Never flag missing
     `Signed-off-by` or `Fixes:` trailers.
8. **Deterministic Build & Lint Checks:**
   - Never report speculative Rust/C/Go compile errors, borrow-checker errors,
     missing imports, or `clippy` lints; Bazel and `--config=clippy-cladefs`
     verify those deterministically.
9. **Test-Only Helpers & Intentional Corruption in Hostile Tests:**
   - Default-to-current format helpers gated behind `#[cfg(any(test, feature = "testing"))]`
     and deliberately malformed inputs in hostile proptests/crash tests are
     required by `AGENTS.md`. Never flag them as production bugs.

## 2. Invalid Dismissals (Real Bugs You Must NOT Dismiss)

1. **Never Dismiss a Reachable Crash, Corruption, or Deadlock as "Unlikely":**
   - In a multi-tenant daemon and crash-resilient storage system, any reachable
     data loss, corruption, deadlock, or panic on untrusted input is real—do
     not dismiss it as "rare in practice" or "only under fault injection".
2. **Never Dismiss Missing Storage-Ratchet Gating:**
   - Production writers must never default to `FORMAT.current` or emit
     version `N+1` fields before `ratchet.storage() >= N+1` (or `fxfs`). Never
     dismiss ungated writes as "only affects rolling upgrades".
3. **Never Dismiss `silent-fallback` Patterns Without Proof:**
   - `if let Ok(..) = ...` with no `else`, `let Ok(..) = ... else { return default }`,
     `.ok()`, or `let _ =` on I/O, head swaps, KMS, or metadata reads can turn
     an error into a sticky wrong answer (board 6908, board 16166, board 16203).
     Only "not found" is an answer; an I/O or decode error is not.
4. **Never Dismiss MadSim-Only Hazards:**
   - Mutable `static` / `thread_local!`, `std::process::exit`, unboxed huge
     `async fn` futures, or `std::time::Instant` / wall-clock deadlines inside
     crates madsim runs break deterministic simulation and CI soak tests.
5. **Never Dismiss Permanent Latching of Transient Errors:**
   - Latching `fatal_err` or leaving `failing_disks` / `EBUSY` set after a
     transient `ENOSPC`, `EIO`, or bucket outage violates CladeFS's transient
     fault recovery invariant (boards 11675, 16683, 17166).
6. **Never Dismiss Weakened Tests or Workarounds Without a Board Task:**
   - Loosening an assertion, lowering seed counts, or choosing test inputs to
     steer around a bug without a `Weakens-tests:` commit trailer or cited
     board task is a high-severity review finding.
