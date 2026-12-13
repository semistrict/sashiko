# CladeFS Domain Research Agenda

CladeFS-specific invariants explored in every component.

## CLADEFS: Storage, DAX, Quarantine, Formats & Simulation

- CLADEFS-1: Which persistent on-disk or bucket formats does this component read or write, how does it enforce `oldest..=current` backward readability and storage/fxfs ratchet gating (`Bucket::ratchet()`), and where could ungated writes leak?
- CLADEFS-2: How does this component enforce the single memory budget (`O_DIRECT`/`F_NOCACHE`, `local_cell::pages`, `host_fs::Fs`, governor headroom) and avoid silent fallbacks to slower paths or default values on error?
- CLADEFS-3: Which slab, quarantine, eviction, DAX fault/seal/UNMAP, or collector/fast-WAL fencing invariants does this component uphold, and what prevents a wedged VM, takeover, or transient fault from stalling reclaim or corrupting live data?
- CLADEFS-4: Which tenant-isolation, KMS/DEK/KEK, or untrusted-input boundaries exist here, and what keeps per-host state off process-wide statics so MadSim remains deterministic and isolated?
