# CladeFS Severity Levels

Calibrate every validated CladeFS finding to one of four severity levels
(`Critical`, `High`, `Medium`, `Low`) based on real impact to stored data,
multi-tenant security, host daemon stability, and upgrade/rollback safety.

## Critical

Defects that cause **silent data loss or corruption**, **cross-tenant isolation
or encryption breaches**, **host memory safety violations**, or **irreversible
storage-format breakage**:
- **Data Loss / Corruption:** Losing `Commit::Ordered` / durable writes across
  crashes or power cuts; collector/GC deleting live objects or objects still
  referenced by a shared fast WAL or active mirror hold/pin; failed DAX disk
  fault mapping zeros over live data; stale epoch/leader overwriting newer head.
- **Cross-Tenant Breach / Encryption Failure:** Reading another tenant's head or
  extent untrusted; dropping, replacing, or leaking tenant KEKs, cell KEKs,
  vdisk DEKs, or cell ownership on head transitions; writing plaintext when
  encryption is enabled; untrusted VM/guest/SQL input causing out-of-bounds
  memory access, arbitrary file access, or host-daemon crash/hang.
- **Quarantine / Slab Use-After-Free:** Reusing a physical memory slab before
  every VM process it was staged to has acknowledged unmap or exited.
- **Irreversible Frozen-Format Breakage:** Breaking readability of any frozen
  version in `oldest..=current`, editing/deleting golden corpus cases in
  `formats/`, or writing new-version records before the home bucket's storage
  or fxfs ratchet is bumped (breaking rolling upgrades / rollbacks).

## High

Defects that **permanently wedge a daemon/cell**, **break transient fault
recovery**, **violate core architectural invariants**, **kill wrong host
processes**, or **weaken verification**:
- **Permanent Latch / Wedge / Hang:** Permanently latching `fatal_err` or
  `failing_disks` on a transient error; shared fast WAL reclaim stalling
  forever after one cell is taken over; `machined` / VMM `Vm::stop()` failing
  to escalate or leaving a cell permanently `EBUSY`; deadlocks or holding locks
  across `.await` / blocking I/O.
- **Misdirected Process Kill:** `cladefsd` sending `SIGKILL` to a long-lived
  host service (e.g. `libsqlite_cladefs_ext.so` client) as if it were a wedged
  VM process.
- **Silent Fallback to Costlier/Wrong Path:** Swallowing an error (`let _ =`,
  `.ok()`, `if let Ok(..)`) and substituting a default value, ignoring a failed
  head swap, or silently falling back from local cache/direct I/O to the bucket
  or OS page cache.
- **Trust-Boundary Panic / DoS:** `.unwrap()`, `.expect()`, unchecked slice
  indexing, or unchecked arithmetic on untrusted wire, virtio, peer, disk, or
  SQL inputs; unbounded allocations/loops from protocol length fields.
- **MadSim / Verification Breakage:** Mutable process-wide `static` /
  `thread_local!` leaking state across simulated hosts; `std::process::exit` in
  daemon code killing the simulator; unboxed giant futures overflowing madsim's
  stack; weakening or bypassing tests/assertions without a `Weakens-tests:`
  justification or board task; accidentally reverting `vendor/firecracker`.
- **Single-Budget / Direct-I/O Violation:** Routing substantial cell or cache
  data through the OS page cache instead of `O_DIRECT`/`F_NOCACHE` +
  `local_cell::pages`, or bypassing `host_fs::Fs` with raw `std::fs` in daemon
  storage paths.

## Medium

Concrete functional bugs, resource leaks, performance/latency regressions, or
incomplete error handling that do not cause data loss, security breaches, or
permanent wedges:
- **Resource & Footprint Leaks:** Leaking file descriptors, `AutoMemCell` on
  cancelled starts, stale `(dev, inode)` footprint ledger entries, uncollected
  earlier-incarnation fast-WAL streams, or partial-release rollback omissions.
- **`fsync` / Hot-Path Stalls:** Running housekeeping (private-page reclaim,
  RSS scans, discard flushing, compaction, verification) synchronously on the
  `fsync` / `COMMIT_DIRTY` reply path.
- **Test Flakiness & Nondeterminism:** Wall-clock timeouts/deadlines racing
  under CI load, nondeterministic iteration/RNG in madsim tests, or missing
  `host_fs::Fs` / fault-injection coverage in new daemon paths.
- **Incomplete Boundary Wiring:** New enum variant, config flag, or env var
  (e.g. `CLADEFS_LOG_LEVEL`) silently ignored in one startup path, or missing
  `Cargo.toml` / `BUILD.bazel` / `MODULE.bazel` / Go `.pb.go` sync.

## Low

Isolated, low-impact defects with no data loss, security, hang, or architectural
invariant impact:
- Misleading error messages or wrong diagnostic/metric labels (that do not mask
  `ENOSPC` or other semantic error codes).
- Stale documentation or glossary terminology (`CONTEXT.md`) that could mislead
  future changes.
- Minor commit hygiene issues (e.g. missing task reference on a known-bug
  workaround comment).
