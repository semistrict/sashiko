+++
title = "Local Cell, WAL, Direct I/O & Cell Page Cache"
paths = [
    "crates/local_cell/**",
    "crates/extent_frame/**",
    "crates/block_device/**",
]
symbols = [
    "PageCache",
    "HostDir",
    "CachedDir",
    "Footprint",
    "BlockDevice",
    "Commit",
]
+++

## Single Memory Budget & Direct I/O

- **Never rely on the OS page cache for cell data (`High`):** Every file
  holding cell data or cache data must bypass the OS page cache (`O_DIRECT` on
  Linux, `F_NOCACHE` on macOS via `bucket_cell::direct` / `local_cell::HostDir`).
  Flag any `direct: bool` fallback or buffered read/write on data files;
  filesystems that cannot bypass must fail hard at open (TASK-433).
- **Cell page cache error recovery (`High`):** `PageCache::drop_pages` and
  disk-error handling must never leave `failing_disks` permanently stuck
  failing once a transient disk fault clears (board 11675).

## Footprint Ledger & `local_cell::sim`

- **Footprint ledger `(dev, inode)` reuse (`Medium`):** Footprint tracking
  keyed by `(dev, inode)` must be cleaned up when directories are removed or
  recreated so a new directory reusing an inode never inherits a stale
  footprint (board 16199).
- **`local_cell::sim` is frozen (`High`):** Flag any new feature, step,
  profile, or check added to `crates/local_cell/src/sim/`. All new simulation
  work belongs in the MadSim world (`crates/cladefs/tests/madsim.rs`).

## `fsync` / Commit Minimalism & BlockDevice

- **Keep `fsync` minimal (`Medium`):** The commit/sync reply path must do
  only what its ordering or durability barrier requires (`Ordered` copies and
  enqueues; stronger levels wait for their barrier). Flag housekeeping work
  (private-page reclaim, RSS scans, discard flushing, compaction, verification)
  added synchronously to `fsync` / `COMMIT_DIRTY` replies (board 16619).
- **Untrusted disk bytes (`High`):** WAL, extent frames, and cell descriptions
  read back from host disk are untrusted; parse through
  `local_cell::untrusted::Cursor` or checked slices under
  `#[deny(clippy::arithmetic_side_effects, clippy::indexing_slicing)]`.
