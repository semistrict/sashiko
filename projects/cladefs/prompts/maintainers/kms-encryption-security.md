+++
title = "Per-Tenant Encryption, KMS, SQLite VFS & WASM"
paths = [
    "crates/extent_keys/**",
    "crates/sqlite_cladefs/**",
    "crates/sqlite_cladefs_ext/**",
    "crates/v8_wasm/**",
    "crates/gc_wasm/**",
]
symbols = [
    "TenantKek",
    "CellKek",
    "VdiskDek",
    "BucketKms",
    "cladefs_vfs",
    "make_version",
]
+++

## Per-Tenant Encryption & Key Hierarchy

- **Preserve DEKs, inherited DEKs, and owner on head transitions (`Critical`):**
  Every head transition (version creation, fork, gateway/WASM update, promote)
  must preserve the cell's DEKs, inherited DEKs, and tenant owner (board 16167).
  Never read another tenant's or parent cell's head untrusted during cross-tenant
  version checks (board 16623).
- **No plaintext leakage & KEK generation continuity (`Critical`):** Encrypted
  images and layout heads must never hold plaintext (boards 16723, 16953).
  Reopened daemons must reload/resolve all active KEK generations cleanly
  (board 16816).
- **KMS shredding & unreachable buckets (`High`):** Shredding must continue
  across reachable buckets when one bucket is unreachable without relying on
  racy wall-clock timeouts (boards 16196, 16265).

## SQLite VFS & Shared Library Boundaries

- **Attacker-controlled SQL (`Critical`):** The `cladefs` SQLite VFS must
  assume SQL queries, page sizes, and database file contents can be
  attacker-controlled (board 16904); validate offsets, page bounds, and locks
  without panicking or corrupting host memory.
- **C symbol visibility (`Medium`):** `libsqlite_cladefs_ext.so` must export
  only its intended SQLite extension entrypoints, never its Rust/C
  dependencies' symbols (board 16887).
- **Close/scan ordering (`Medium`):** Ensure closing a SQLite cell does not
  race with concurrent `files_holding` scans or leave dangling segment paths
  (board 17200).
- **Shared WASM cache (`Medium`):** Verify concurrent gofers sharing a
  `--wasm-cache` file use atomic write-and-rename / locking rather than
  corrupting each other's cache (board 17010).
