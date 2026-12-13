# CladeFS Trust Boundary & Multi-Tenant Security Audit

One `cladefsd` extent daemon serves every tenant on its host. Audit every
modified trust boundary against these concrete invariants:

## Untrusted Inputs (Whoever Produced Them)

1. **VM Process Wire (`cladefs_wire`, `cladefsd::codec`):**
   - Requests arrive over per-tenant VM sockets from jailed VM processes.
   - Verify flags are validated against a per-kind mask before any handler acts.
   - Verify ranges cannot overflow `u64` or exceed the largest DAX window.
   - Verify paths cannot escape their directory (`..`, absolute paths, symlinks).
   - Verify response/allocation work is bounded by protocol limits, never raw
     wire length fields.
2. **Guest Virtio Chains (`virtio_extent`, `libmachine`, `vendor/firecracker`):**
   - Guest physical addresses, descriptor lengths, dirty runs, and `COMMIT_DIRTY`
     requests are guest-controlled. Check bounds, alignment, and integer
     overflows before touching host memory or staging slabs.
3. **Peer Replica Logs, Migration Files, Parts & Bucket Objects Before MAC:**
   - Verify MAC / authenticated decryption completes before trusting lengths,
     offsets, or structural fields.
4. **Host Disk Data Read Back (WAL, Frames, Descriptions, Journals):**
   - Parse through `local_cell::untrusted::Cursor` or checked slices (`get`,
     `split_at_checked`, `checked_add`) under
     `#[deny(clippy::arithmetic_side_effects, clippy::indexing_slicing)]`.
5. **Cross-Tenant & Encryption Boundaries (`extent_keys`, `cladefsd`, `cladefs-gateway`):**
   - Never read a parent cell's or another tenant's head untrusted (board 16623).
   - Head transitions must never drop or replace a cell's DEKs, inherited DEKs,
     or tenant owner (board 16167).
   - Encrypted images/heads must never leak plaintext (board 16953).
   - KMS shredding must handle unreachable buckets cleanly without silent drops.
6. **SQLite VFS (`sqlite_cladefs`, `sqlite_cladefs_ext`):**
   - Assume SQL queries and database pages can be attacker-controlled (board 16904).
   - Shared library `libsqlite_cladefs_ext.so` must not leak dependency C
     symbols into host processes (board 16887).
7. **Kernel / `unsafe` Lifetimes (`ublk`, `io_uring`, `uffd`, `libmachine` HVF):**
   - Kernel-borrowed buffers must stay pinned/alive until completion in types
     (prefer `PollAdd` over raw pointer reads); signal interrupts (`EINTR`)
     must not drop in-flight buffers.
