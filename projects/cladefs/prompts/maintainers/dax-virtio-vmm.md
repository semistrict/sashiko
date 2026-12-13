+++
title = "DAX, Virtio Extent Device, Firecracker & libmachine/machined"
paths = [
    "crates/virtio_extent/**",
    "crates/extent_device/**",
    "crates/libmachine/**",
    "crates/libmachine-firecracker/**",
    "crates/libmachine-agent/**",
    "crates/machined/**",
    "crates/machine_net/**",
    "crates/unkernel_host/**",
    "gpl/**",
]
symbols = [
    "virtio_extent",
    "COMMIT_DIRTY",
    "F_DISK",
    "F_PMEM_WINDOW",
    "F_DAX",
    "AutoMemCell",
    "DeleteMachine",
    "RestoreMachine",
]
+++

## DAX Window & Virtio Fault Safety

- **Never map zeros over live data on failed DAX fault (`Critical`):** A
  failed DAX disk fault (e.g. after cold discard or transient `EIO`/`EINVAL`
  from the part cache) must fail the fault cleanly and never map a zero page
  over a live sibling (boards 16129, 16703).
- **DAX fault vs seal & UNMAP races (`Critical`):** Trace every concurrent
  interleaving between guest DAX faults, `COMMIT_DIRTY` / seal, rebind, and
  `UNMAP`/discard. Check `dead-ends/` before modifying DAX locking or
  `invalidate_lock` / `uffd` paths.
- **Guest virtio chains are untrusted (`Critical`):** Validate descriptor
  lengths, guest physical address ranges, alignment, and dirty-run spans once
  at the `virtio_extent` boundary with checked arithmetic.

## Firecracker, `libmachine` & `machined` Lifecycle

- **HVF `Vm::stop()` escalation & cancellation (`High`):** On macOS HVF,
  `Vm::stop()` must escalate to `SIGTERM`/`SIGKILL` so `DeleteMachine(Force=true)`
  never hangs forever on a wedged `machined-vm` helper, and forcing a stop
  must release cells rather than leaving them permanently `EBUSY` (boards
  15879, 16683).
- **Shutdown, restore & pause safety (`High`):** `Machines::close` and
  `RestoreMachine` must wire cancellation and timeouts (`hvf::Vm::command`
  must not wait untimed), Linux embedded mode must not leak `AutoMemCell` on
  cancelled start (board 17168), and `libmachine-firecracker` must not pause
  or restore VMs while virtio device workers are still active, nor omit
  partial-release rollback on `PATCH /cladefs/extents` (board 17169).
- **Unfrozen `libmachine` formats:** `libmachine` snapshots and agent wire
  protocols are intentionally unfrozen (do not demand backward compatibility;
  do require strict version rejection by name).
