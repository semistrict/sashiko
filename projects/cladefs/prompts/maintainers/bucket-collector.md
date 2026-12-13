+++
title = "Bucket Storage, Collector, Mirrors & Frozen Formats"
paths = [
    "crates/bucket_cell/**",
    "crates/formats/**",
    "crates/formats_macros/**",
    "formats/**",
    "specs/**",
]
symbols = [
    "Ratchet",
    "Gates",
    "Collector",
    "FastWal",
    "SharedFastWal",
    "ObjectBucket",
    "BucketRegistry",
]
+++

## Frozen Formats & Storage-Version Ratchets

- **Old versions stay readable forever (`Critical`):** Every persistent format
  family under `formats/` must continue reading `oldest..=current` through
  `Format::check` and refuse any other version by name. Flag any edit or
  deletion of existing golden corpus files in `formats/` or any raised `oldest`
  bound.
- **New versions wait for the ratchet (`Critical`):** Production encoders must
  take an explicit format/storage version (never defaulting to `FORMAT.current`,
  which belongs only behind `#[cfg(any(test, feature = "testing"))]`) and gate
  version `N+1` output behind `ratchet.storage() >= N+1` (or `fxfs`).
  `Bucket::ratchet()` must be delegated explicitly on every wrapper.
- **Reject illegal field combinations (`High`):** Any new format decode path
  must explicitly reject invalid combinations of newly added fields and test
  mixed-version rollback readability and in-flight upgrade crash recovery.

## Collector, Fast WAL & Multi-Bucket Mirrors

- **Collector fencing must be atomic with deletes (`Critical`):** Never check
  pass fencing once before a batch of deletes and treat it as atomic if a
  concurrent takeover or fast-WAL write can interleave (board 16169, 16324).
  Verify that TLA+ rules/guards in `specs/` ship with both `Reaches*.cfg` and
  failing `No*.cfg` mutations.
- **Shared fast WAL reclaim & takeover (`High`):** Reclaim must never stall
  permanently when one cell on a shared stream is taken over by another host
  (board 16164); streams from earlier daemon incarnations must be swept
  (board 16165); after a stream fence, other healthy cells on the host must not
  stay stuck on the cold path until reopened (board 16170).
- **Promotion & head transitions (`Critical`):** `Writer::acknowledge_with_checkpoint`
  must never return `Ok` without actually cutting a promotion over (board 16168).
  Failed head swaps must never be swallowed as success (board 16166).
- **Multi-bucket mirrors & bucket probes (`Medium`):** Mirror creation must
  hold its pin in the target bucket and hold in the home bucket before writing
  its marker. Bucket probes must handle legal S3/GCS bucket names containing
  `-`, `_`, or `.` (board 16191) and preserve `Refused(NoBucket(..))` vs
  `Unavailable` semantics.
- **No-full / wasm32 feature cleanliness (`Low`):** Keep `bucket_cell` clean
  when built without the `full` feature (wasm32 builds, board 16378).
