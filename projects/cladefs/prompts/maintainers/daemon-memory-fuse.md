+++
title = "Extent Daemon, Physical Memory, Quarantine, FUSE & ublk"
paths = [
    "crates/cladefsd/**",
    "crates/cladefs_core/**",
    "crates/cladefs_wire/**",
    "crates/cladefs_gofer/**",
    "crates/cladefs_fskit/**",
    "crates/cladefs_fs/**",
    "crates/cladefs_9p_guest/**",
    "crates/cladefs_lisafs_guest/**",
    "crates/cladefs_nfs_guest/**",
    "crates/libcladefs/**",
]
symbols = [
    "Daemon",
    "Arena",
    "EvictionToken",
    "Quarantine",
    "Governor",
    "export_dax",
    "ublk",
    "ServeMemory",
]
+++

## Physical Memory, Slabs & Quarantine

- **Quarantine before slab reuse (`Critical`):** A 1 MiB slab freed from the
  extent cache must remain in quarantine until every VM process it was staged
  to (`STAGE_MAP`) has acknowledged unmap or exited. A wedged VM process
  (killed but not yet exited) must be counted as still holding its slabs,
  never freed early (board 8535).
- **Never `SIGKILL` host services as VM processes (`High`):** Long-lived host
  services (such as `libsqlite_cladefs_ext.so` clients) share `cladefsd` but
  do not hold mapped DAX slabs; closing a cell or stalling must never cause
  `cladefsd` to `SIGKILL` them (boards 16949, 16955).

## Transient Faults, `export_dax`, FUSE & Gofer

- **No permanent `fatal_err` latching (`High`):** `export_dax.rs` and daemon
  I/O loops must never permanently latch a fatal error on a single transient
  storage error, nor silently discard writes on export stop/drain (board 17166).
- **Gofer demand-fault vs discard/revocation (`Critical`):** Demand-fault
  publication and partial discard in `cladefs_gofer` must be serialized with
  revocation so stale pages are never published after revocation (board 17073).
- **Boot prefetch & FUSE read paths (`Medium`):** Speculative tree warming
  must not pollute boot-read prediction evidence (board 16948), and taken FUSE
  disk forks must not prefetch into memory that their reads bypass or fetch
  predicted parts twice (boards 16960, 16968, 16978).
- **No `std::process::exit` & no blocking on async workers (`High`):** Peer
  accept errors or daemon faults must never call `std::process::exit` (kills
  the entire MadSim process — board 16385). Blocking filesystem work must stay
  off async workers and outside locks.
- **Kernel/`unsafe` I/O lifetimes (`High`):** In `ublk` / `io_uring` / `uffd`,
  tie kernel-borrowed buffers to completion in types (prefer `PollAdd` over
  raw pointer reads) and handle `EINTR` without dropping in-flight buffers.
- **Env/config precedence (`Medium`):** Environment overrides such as
  `CLADEFS_LOG_LEVEL` must not be silently ignored when running from a config
  file (board 16969).
