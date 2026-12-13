# CladeFS Inline Review Report Template

Format the final review report as clean, concise, developer-friendly plain text
with inline diff anchors (no LKML email boilerplate, no `Signed-off-by` demands):

Commit: <short-sha> — <subject>
Summary: <1-2 sentence overview of confirmed findings and highest severity>

For each confirmed finding (ordered Critical -> High -> Medium -> Low):

---
[<Severity>] <Short title> (<file>:<line> in <function_or_symbol>)
Category: <category>
Pre-existing: <yes|no>

> <1-3 verbatim anchor lines from the diff or file>

<Concise explanation tracing the concrete execution path from entry point to failure,
naming the broken invariant (e.g. frozen format ratchet, quarantine, silent fallback,
trust boundary, madsim determinism) and why existing guards do not prevent it.>

Reproducer / Verification:
<Concrete test shape: e.g. madsim workload/seed, Shuttle/Loom model, hostile proptest
edge input, host_fs::crash cut, or fault_injection window that would turn red.>
---

If there are no confirmed findings, do not emit filler.
