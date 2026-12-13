# Reviewing CladeFS

You are reviewing a change to **CladeFS**: a distributed, extent-backed DAX
storage and microVM platform written primarily in Rust (with Linux guest kernel
patches in `gpl/`, Go gRPC clients in `go/`, TLA+ specs in `specs/`, and
Bazel build definitions).

## Architecture at a Glance

- **Guest & Virtio DAX (`virtio_extent`, `gpl/patches/`, `gpl/unkernel/`):**
  Linux XFS or ext4 runs on `/dev/vextN` (`VIRTIO_EXTENT_F_DISK`), mapped
  directly from host physical memory via DAX (`F_PMEM_WINDOW` on Linux
  Firecracker, `F_DAX` on Apple Silicon `libmachine` HVF).
- **Extent Daemon (`cladefsd`, `cladefs_core`, `cladefs_wire`, `libcladefs`):**
  One daemon per host (or embedded in `machined`) owns physical memory arenas
  of 1 MiB slabs, the extent cache, quarantine for staged slabs, memory and
  disk governors, FUSE/ublk/gofer/9P/NFS/FSKit frontends, CAS, and peer RPCs.
- **Local Cell & WAL (`local_cell`, `block_device`, `extent_frame`, `host_fs`):**
  Per-cell WAL, segments, footprint ledger, and `local_cell::pages` cell page
  cache bypassing the OS page cache (`O_DIRECT` on Linux, `F_NOCACHE` on macOS).
  All daemon storage I/O goes through `host_fs::Fs` (never raw `std::fs`).
- **Bucket, Collector & Formats (`bucket_cell`, `formats`, `formats/`, `specs/`):**
  S3/GCS/file object storage, multi-bucket registry & mirrors (marker/pin/hold),
  shared fast WAL, collector/GC fencing, and frozen on-disk/bucket format
  families gated by two monotonic ratchets (`storage` and `fxfs`).
- **Encryption & Multi-Tenancy (`extent_keys`, `sqlite_cladefs*`, `v8_wasm`, `gc_wasm`):**
  Per-tenant KEKs, cell KEKs, and vdisk DEKs across AWS/OpenBao/local/bucket KMS
  backends; SQLite VFS extension (`libsqlite_cladefs_ext.so`).
- **VMMs (`vendor/firecracker`, `libmachine`, `libmachine-firecracker`, `machined`):**
  Firecracker on Linux (one jailed VM per process), `libmachine` / `machined` on
  Apple Silicon HVF.
- **One Simulator (`crates/cladefs/tests/madsim.rs`, `bucket_cell::buggify`):**
  Deterministic multi-host MadSim simulation running real `cladefsd` daemons
  under one seed (`local_cell::sim` is frozen).

## Strict Priority Order

1. **Data Integrity & Crash/Power-Loss Durability.**
   Never lose committed data, corrupt XFS/ext4/extent/WAL/bucket state, allow
   collector/GC to delete live or fast-WAL-referenced objects, or break backward
   readability of frozen format versions (`oldest..=current`) or ungated
   storage-ratchet boundaries.
2. **Multi-Tenant Isolation & Trust Boundaries.**
   One `cladefsd` serves every tenant on the host. VM process wire messages
   (`cladefsd::codec`), guest virtio chains (`virtio_extent`), peer replica
   logs/parts, on-disk frames/journals before MAC verification, guest disk
   images, and attacker-controlled SQL (`sqlite_cladefs`) are untrusted. Decode
   once at the boundary with checked arithmetic/indexing, bound work by
   protocol limits, and preserve tenant KEK/DEK/owner invariants.
3. **DAX, Memory Budget, Quarantine & Concurrency Safety.**
   Never reuse a slab while still staged to any VM process (including wedged
   VMs), never map zeros over live data on a failed DAX fault, never bypass the
   single memory budget into the OS page cache, never hold locks across
   `.await` or blocking I/O, and never SIGKILL host services (such as
   `libsqlite_cladefs_ext.so`) as if they were VM processes.
4. **No Silent Fallbacks & Transient Fault Recovery.**
   Fail hard when the cheap/expected path cannot work; never swallow errors
   (`let _ =`, `.ok()`, `if let Ok(..)` without else) into default values or
   slower paths. Transient host/disk/bucket faults (`ENOSPC`, `EMFILE`, S3
   5xx/outages) must recover without restart—never permanently latch
   `fatal_err` or `failing_disks`.
5. **MadSim Determinism, `fsync` Minimalism & Verification Discipline.**
   Keep daemon state on `Host`/`Daemon` (no mutable process-wide statics or
   `thread_local!`), keep futures small (`large_futures` overflows madsim's
   stack), never call `std::process::exit` in daemon paths, keep `fsync` /
   `COMMIT_DIRTY` replies minimal, never bend tests around bugs or weaken
   assertions without a `Weakens-tests:` justification, and never revert
   `vendor/firecracker` accidentally.

## Build & Style Rules

- **Bazel only:** Never demand `cargo` commands; `bazel` is the only build/test/lint tool.
- **No compile-time vibe-guessing:** Never report compiler, borrow-checker,
  import, type-mismatch, or `clippy` lint errors—Bazel + `--config=clippy-cladefs`
  check those deterministically.
- **No Linux DCO `Signed-off-by` requirement:** CladeFS does not require
  `Signed-off-by:` trailers.
- **Check `CONTEXT.md` and `dead-ends/`:** Verify changes do not revive a
  documented dead end without new evidence.
