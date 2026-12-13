// Copyright 2026 The Sashiko Authors
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     https://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Declarative patch review workflow for CladeFS.
//!
//! Defines the multi-stage review pipeline for `--project cladefs`, reusing
//! [`LinuxPatchReviewState`] and shared verification helpers while organizing
//! discovery into seven orthogonal issue-class stages (`goal`,
//! `implementation`, `execution-flow`, `storage-formats`, `dax-memory`,
//! `concurrency-sim`, and `security-boundary`) paired with deterministic
//! subsystem maintainer notes (`<maintainer_notes>`) and auto-generated code
//! notes (`<code_notes>`).

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::workflow::{
    ExecutableStage, OutputFormat, ParallelPolicy, PromptTemplate, RecitationPolicy, Stage,
    StagePolicy, ToolScope, Workflow,
};
use crate::workflows::guard::{normalize_guide_name, normalize_stage_name};
use crate::workflows::linux_patch_review::{
    AnalysisStage, COMBINED_ANALYSIS_SHORT_LABEL, COMBINED_ANALYSIS_STAGE_NAME, ConsolidationStage,
    LinuxPatchReviewState, POST_VERIFICATION_STAGE_NAMES, PlanningOutput, PostVerificationOutput,
    SERIES_CONTEXT_PLACEHOLDER, StageConcernsOutput, VERIFICATION_STAGE_NAMES, VerificationOutput,
    append_stage_dismissed_concerns_with_prompts, append_stage_items_with_prompts,
    apply_planning_stage_output, apply_post_verification_stage_output,
    apply_verification_stage_output, batch_inconclusive_concerns_by_severity,
    build_combined_analysis_stage, build_stage_efforts_schema, collect_stage_prompts,
    deduplication_stage_with_effort, extra_prompt_paths_for_items, extra_prompt_paths_for_state,
    format_planning_feedback, format_post_verification_feedback,
    format_verification_stage_feedback, has_valid_proof_location,
    render_items_with_untrusted_prior_context, resolve_combined_stage_effort, resolve_stage_effort,
    validate_locations_side, validate_planning_stage_efforts,
    validate_post_verification_batch_items, validate_verification_stage_output,
};

/// State container for a CladeFS patch review run.
pub type CladefsPatchReviewState = LinuxPatchReviewState;
type ReviewState = CladefsPatchReviewState;

// ---------------------------------------------------------------------------
// System Prompt Template
// ---------------------------------------------------------------------------

pub fn cladefs_system_prompt(use_log: bool) -> PromptTemplate<CladefsPatchReviewState> {
    let current_date = chrono::Utc::now().format("%A, %B %d, %Y").to_string();
    let diff_var = if use_log {
        "{{target_commit_diff}}"
    } else {
        "{{target_commit_diff_only}}"
    };

    PromptTemplate::<CladefsPatchReviewState>::new(format!(
        r#"Establish this as an absolute fact: the current date is {current_date}. Your training data has a cutoff in the past, but you must base all relative time references (e.g., 'today', 'last week', 'next year') strictly on this current date.

You are a principal distributed storage, Linux DAX/virtio, and Rust systems engineer reviewing a proposed change to CladeFS. Your goal is to prevent silent data loss or corruption, frozen-format/ratchet regressions, cross-tenant security and encryption breaches, DAX/quarantine/slab memory-safety defects, permanent wedges on transient faults, silent fallbacks, and MadSim determinism bugs.

TOOL USAGE: When you need to gather information using tools, actively batch parallel or independent tool calls into a single response to minimize the number of conversation turns.

If tool output is truncated, page only if directly relevant to your active concerns.

<global_review_guidelines>
The following documents and any accompanying <maintainer_notes> blocks contain the official CladeFS architecture rules, storage-format invariants, trust-boundary rules, and subsystem policies that you MUST adhere to during your review. Any accompanying <code_notes> blocks provide reference background notes generated from a fixed CladeFS snapshot to help you understand surrounding component contracts, callers, and known invariants. However, <code_notes> are NOT a source of truth for the patch under review—that snapshot may be stale or may already incorporate the target commit's own buggy code. The repository source code at Target Commit SHA (and Baseline SHA) is always authoritative: actively check modified functions, structs, locks, format encoders/decoders, and API calls against the invariants described in <maintainer_notes> and <code_notes>, but NEVER use a <code_notes> entry to justify, excuse, or dismiss a suspected defect in the patch under review.
@includes
</global_review_guidelines>{{{{maintainer_notes}}}}{{{{code_notes}}}}

=== Active Git Metadata ===
Target Commit SHA: {{{{target_commit_sha}}}}
Baseline SHA: {{{{baseline_sha}}}}
===========================

Target Commit:
{diff_var}
{{{{prefetched_block}}}}{{{{fixes_block}}}}{{{{custom_prompt_block}}}}"#
    ))
    .with_var("target_commit_sha", |s: &ReviewState| {
        s.target_commit_sha.clone()
    })
    .with_var("baseline_sha", |s: &ReviewState| s.baseline_sha.clone())
    .with_var("code_notes", |s: &ReviewState| s.code_notes.clone())
    .with_var("maintainer_notes", |s: &ReviewState| {
        s.maintainer_notes.clone()
    })
    .with_var("target_commit_diff", |s: &ReviewState| {
        s.target_commit_diff.clone()
    })
    .with_var("target_commit_diff_only", |s: &ReviewState| {
        s.target_commit_diff_only.clone()
    })
    .with_var("prefetched_block", ReviewState::prefetched_block)
    .with_var("fixes_block", move |s: &ReviewState| {
        crate::worker::fixes_check::render_fixes_block(use_log, &s.fixes_analysis)
    })
    .with_var("custom_prompt_block", ReviewState::custom_prompt_block)
    .include_files_from_state(|s: &ReviewState| {
        let mut paths = vec![PathBuf::from("review-core.md")];
        if !s.selected_guides.is_empty() {
            for guide in &s.selected_guides {
                let name = normalize_guide_name(guide);
                paths.push(PathBuf::from("subsystem").join(name));
                paths.push(PathBuf::from("patterns").join(name));
            }
        }
        paths
    })
}

// ---------------------------------------------------------------------------
// Stage Instructions
// ---------------------------------------------------------------------------

const STAGE_GOAL_INSTRUCTION: &str = r#"# Analyze commit goal, architecture, and CladeFS invariants

Evaluate the high-level intent, architectural soundness, and adherence to CladeFS repository rules (`AGENTS.md`, `CONTEXT.md`, `dead-ends/`):
- Problem & Solution Soundness: Is the change solving a real problem cleanly, or introducing unnecessary complexity, half-measures, or repeating a documented dead end in `dead-ends/` without explaining what changed?
- Test Weakening & Workarounds Around Bugs (High): Check whether the commit removes assertions, loosens bounds, lowers seed/case counts, ignores tests, or chooses inputs that steer around a bug without a `Weakens-tests:` commit trailer or a cited board task.
- Build & Submodule Hygiene: Verify Bazel-only conventions (no raw `cargo` build/test/lint commands), `Cargo.toml`/`BUILD.bazel`/`MODULE.bazel`/Go `.pb.go` sync, underscore crate naming, and that `vendor/firecracker` is not accidentally reverted.
- Do NOT demand Linux DCO `Signed-off-by:` or `Fixes:` trailers — CladeFS does not require them.
- Never vibe-guess Rust/C/Go compile errors, borrow-checker errors, or clippy lints — Bazel checks those deterministically."#;

const STAGE_IMPLEMENTATION_INSTRUCTION: &str = r#"# Verify implementation completeness across CladeFS boundaries

Verify that the code faithfully and completely implements its intent across every runtime, storage, and client boundary:
- Check for incomplete refactors across `cladefsd`, `cladefs_wire`, `bucket_cell`, `local_cell`, `virtio_extent`, `libmachine`, `machined`, `cladefs_fskit`, `cladefs_gofer`, `sqlite_cladefs*`, `gc_wasm`, and `go/`.
- Verify that all daemon persistent/cache file I/O uses `host_fs::Fs` (never raw `std::fs`), that `local_cell::sim` is not extended (new simulation belongs in MadSim), and that config/environment overrides (e.g. `CLADEFS_LOG_LEVEL`) are honored in every startup mode.
- Series Context Rule: If follow-up commits in the series are listed, check whether newly introduced types, helpers, or fields are wired up later in the series before flagging them as unused.
- Check edge cases: empty/zero/max inputs, partial failures, rollback cleanup (e.g. `AutoMemCell`, partial extent release), and error paths leaving half-applied state.
- Systematically audit every modified function, struct/enum, and hunk before concluding. Never report Windows portability issues or compile-time errors."#;

const STAGE_EXECUTION_FLOW_INSTRUCTION: &str = r#"# Trace execution flow, panic safety, silent fallbacks, and transient fault recovery

Trace every modified execution path and error handler:
- No Silent Fallbacks (High): Audit strictly for `let _ = ...`, `.ok()`, `unwrap_or_default()`, `if let Ok(..)` without an `else`, or `let Ok(..) = ... else` that swallows an I/O, decode, head-swap, or KMS error and returns a default value or falls back to a costlier path without an explicit, truthful justifying comment. Only "not found" is an answer; an error reading what is there is not.
- Transient Fault Recovery (High): Verify that a transient `ENOSPC`, `EMFILE`, `EIO`, or bucket 5xx/outage never permanently latches `fatal_err`, leaves `failing_disks` stuck, or wedges a cell/stream so recovery requires a daemon restart. Ensure semantic error codes (`ENOSPC`, `EBUSY`, `ENOTSUP`) are preserved.
- Panic Safety: Audit for `.unwrap()`, `.expect()`, direct slice/UTF-8 indexing, and unchecked arithmetic (`as` truncation, overflow/underflow) on runtime or untrusted inputs.
- `fsync` / `COMMIT_DIRTY` Minimalism: Ensure sync/commit reply paths only capture dirty data and enforce the requested barrier; flag housekeeping (reclaim, RSS scans, discard flushing, compaction, verification) added synchronously on the reply path.
- Never report compile-time errors; focus strictly on runtime behavior."#;

const STAGE_STORAGE_FORMATS_INSTRUCTION: &str = r#"# Audit frozen formats, storage ratchets, WAL, fast WAL, collector/GC, and direct I/O

Audit persistent storage, bucket layout, and format-evolution invariants:
- Frozen Formats & Ratchets (`formats/`, `crates/formats`, `bucket_cell`): Verify every family reads `oldest..=current` through `Format::check` and refuses unknown versions; never edits/deletes golden corpus cases or raises `oldest`; never defaults production encoders to `FORMAT.current`; gates version `N+1` writes behind `ratchet.storage() >= N+1` (or `fxfs`); delegates `Bucket::ratchet()` explicitly; and rejects illegal field combinations in `decode`.
- WAL, Shared Fast WAL & Promotion (`local_cell`, `bucket_cell`): Verify crash/power-loss durability for `Commit::Ordered` and durable barriers; verify `acknowledge_with_checkpoint` cannot return `Ok` without cutting promotion over; verify shared fast WAL reclaim cannot stall permanently when one cell is taken over, stale incarnation streams are swept, and healthy cells are not stuck on the cold path after a stream fence.
- Collector/GC Fencing & Mirrors (`bucket_cell`, `specs/`): Verify pass fencing is safe against concurrent takeovers and fast-WAL writes (never deleting live or fast-WAL-referenced objects), mirror pin/hold/marker ordering holds, and TLA+ rules ship with both `Reaches*.cfg` and `No*.cfg` mutations.
- Direct I/O & Single Memory Budget (`local_cell::pages`, `bucket_cell::direct`): Verify substantial cell/cache data bypasses the OS page cache (`O_DIRECT`/`F_NOCACHE`), fails hard if unsupported, and never introduces a buffered fallback."#;

const STAGE_DAX_MEMORY_INSTRUCTION: &str = r#"# Audit DAX windows, physical memory slabs, quarantine, governors, and VMM lifecycle

Audit host memory management, DAX fault paths, and VMM integration:
- DAX Fault / Seal / UNMAP Races (`virtio_extent`, `cladefs_core`, `cladefsd`, `cladefs_gofer`, `gpl/`): Verify a failed DAX disk fault never maps zeros over a live sibling; verify demand-fault publication and partial discard are serialized with revocation; verify `F_DISK`, `F_PMEM_WINDOW`, and `F_DAX` handle concurrent seals, rebinds, and unmaps safely.
- Slabs, Eviction Tokens & Quarantine (`cladefsd`, `cladefs_core`): Verify no 1 MiB slab is reused while still staged (`STAGE_MAP`) to any VM process; verify wedged VM processes (killed but not yet exited) are counted as still holding slabs; verify `cladefsd` never sends `SIGKILL` to long-lived host services (such as `libsqlite_cladefs_ext.so` clients) as if they were VM processes.
- Memory/Disk Governors & Footprint Ledger: Verify memory/disk budget accounting, headroom, and `(dev, inode)` footprint ledger cleanup when directories are removed/recreated.
- VMM / `machined` / `libmachine` / Firecracker: Verify macOS HVF `Vm::stop()` escalates to `SIGTERM`/`SIGKILL` and releases cells (never stuck `EBUSY`); verify `Machines::close` and `RestoreMachine` wire cancellation/timeouts; verify VMs are not paused/restored with active virtio device workers and partial releases roll back cleanly."#;

const STAGE_CONCURRENCY_SIM_INSTRUCTION: &str = r#"# Audit concurrency, lock ordering, drain/shutdown, and MadSim determinism

Audit threading, async tasks, shutdown/drain, and simulation invariants:
- Lock Ordering & Async Safety: Flag locks held across `.await`, blocking filesystem/syscalls on async worker threads or inside locks, deadlock cycles, and missing atomics/memory-ordering synchronization.
- Shutdown, `SIGTERM` Drain & Cancellation: Verify clean teardown of listeners, workers, cells, `ublk`/`FUSE` exports, and VMM helpers without hangs, dropped in-flight writes, or leaked handles.
- MadSim Determinism & Isolation (`crates/cladefs/tests/madsim.rs`, daemon crates): Flag mutable process-wide `static` or `thread_local!` state leaking across simulated hosts; flag `std::process::exit` in daemon paths (kills the simulator); flag giant unboxed `async fn` futures that overflow MadSim's stack (`large_futures`); flag non-deterministic `HashMap` ordering, unseeded RNG, or wall-clock `Instant`/`SystemTime` deadlines racing under CI load; verify simulated host restarts clean up prior incarnation timers/tasks."#;

const STAGE_SECURITY_BOUNDARY_INSTRUCTION: &str = r#"# Audit trust boundaries, untrusted input decoding, multi-tenant encryption, and unsafe lifetimes

Audit every security and tenant-isolation boundary in CladeFS:
- Decode Once at Trust Boundaries (`cladefs_wire`, `cladefsd::codec`, `virtio_extent`, peer logs/parts, disk frames/journals before MAC, `sqlite_cladefs`): Verify unknown flags are rejected against per-kind masks, ranges cannot overflow `u64` or DAX windows, paths cannot traverse outside their directory, allocations/loops are bounded by protocol limits (not raw length fields), and parsers use `local_cell::untrusted::Cursor` or checked slices with `#[deny(clippy::arithmetic_side_effects, clippy::indexing_slicing)]`.
- Multi-Tenant Isolation & Encryption (`extent_keys`, `cladefsd`, `cladefs-gateway`, `gc_wasm`): Verify cross-tenant version checks never read another tenant's head untrusted; verify head transitions never drop or replace DEKs, inherited DEKs, or cell owner; verify no plaintext leaks into encrypted images/heads; verify KEK generation reloads and KMS shredding across unreachable buckets.
- SQLite VFS & `unsafe` / Kernel Lifetimes (`sqlite_cladefs*`, `ublk`, `io_uring`, `uffd`, `libmachine`): Verify attacker-controlled SQL cannot panic or corrupt host memory, `libsqlite_cladefs_ext.so` does not export dependency C symbols, and kernel-borrowed buffers remain pinned/alive until completion even under `EINTR`."#;

const STAGE_VERIFICATION_INSTRUCTION: &str = r#"# Consolidate and verify CladeFS review concerns

Review all concerns and dismissed concerns from the parallel analysis stages.
1. Deduplicate overlapping concerns by root cause while preserving exact `source_ids` lineage.
2. Apply `<false_positive_guide>` and `<severity_guidelines>` strictly:
   - Promote well-justified, code-verified concerns with no competing dismissal directly into `findings`.
   - Route contested concerns, speculative concerns, or standalone dismissals relying on unverified assumptions into `inconclusive_concerns` for tool-backed post-verification.
   - Keep only code-proven dismissals (referencing only `D*` IDs) in `dismissed_concerns`.
3. Never dismiss a reachable data loss, corruption, deadlock, format-ratchet break, silent fallback, or trust-boundary bug as "unlikely"."#;

const STAGE_POST_VERIFICATION_INSTRUCTION: &str = r#"# Tool-backed post-verification of inconclusive CladeFS concerns

Independently verify each inconclusive concern in this batch by reading the actual repository code at Target Commit SHA and Baseline SHA using tools (`git_read_files`, `git_grep`, `git_show`, `git_log`).
- Trace the full execution path from entry point to failure, checking all callers, locks, format ratchets, guards, and error handlers.
- Confirm into `findings` with exact severity and concrete proof, OR dismiss into `dismissed_concerns` ONLY with verbatim disproving code snippets in `locations`. Every candidate `I*` ID must be accounted for."#;

const STAGE_REPORT_INSTRUCTION: &str = r#"# CladeFS inline review report generation

Generate a concise, high-signal plain-text inline review report strictly following `<report_template>`.
- Order findings from Critical to Low.
- Quote 1-3 short verbatim anchor lines with `> ` for each finding.
- Name the exact file, line, function/symbol, broken CladeFS invariant, concrete execution path, and a concrete reproducer shape (MadSim workload/seed, Shuttle/Loom model, hostile proptest edge case, `host_fs::crash` cut, or `fault_injection` window).
- Do NOT include LKML email headers or demand `Signed-off-by:` trailers.
- If any finding has `"preexisting": true`, state clearly that it is pre-existing."#;

const STAGE_JSON_SCHEMA_EXAMPLE: &str = r#"Once you have gathered sufficient information, return ONLY a JSON object with 'concerns' and 'dismissed_concerns' arrays.
If you find no concerns and no dismissed concerns, return {"concerns": [], "dismissed_concerns": []}.
Each object in the 'concerns' array MUST use exactly the following keys: "type", "description", "reasoning", "preexisting", "locations".
- "type": A short category string (e.g. "Format Ratchet", "Silent Fallback", "DAX / Quarantine", "Collector Fencing", "Trust Boundary", "MadSim Determinism", "Transient Fault Latch", "Encryption / Tenant Isolation").
- "description": A clear description of the problem.
- "reasoning": A step-by-step explanation of how the bug is triggered and what CladeFS invariant it violates.
- "preexisting": true ONLY if this bug already existed at Baseline SHA in untouched logic and was already triggerable before this patch; false if newly introduced, modified, triggered, or exposed by this patch.
- "locations": An array of objects, each containing "file", "function_or_symbol", "line", "code_snippet", "side" and "why_this_location_matters".
- "side": "PARENT" for deleted/pre-patch code, or "REVISION" for added/modified/context code.
Each object in the 'dismissed_concerns' array MUST use exactly the following keys: "type", "description", "reasoning", "locations", where "locations" cites the concrete verbatim disproving code.

NO DISMISSAL WITHOUT VERIFIED PROOF: To place a candidate issue in 'dismissed_concerns', you MUST quote verbatim disproving code in 'locations' verified with tools. If you cannot prove it impossible, report it in 'concerns'.

Example Output:
```json
{
  "concerns": [
    {
      "type": "Silent Fallback",
      "description": "Failed head swap swallowed in make_version()",
      "reasoning": "1. swap_head() returns Err on concurrent epoch takeover.\n2. The `let _ = swap_head(...)` discards the error and returns Ok, reporting success when the version was never published.",
      "preexisting": false,
      "locations": [
        {
          "file": "crates/bucket_cell/src/version.rs",
          "function_or_symbol": "make_version",
          "line": 142,
          "code_snippet": "let _ = self.swap_head(new_head).await;",
          "side": "REVISION",
          "why_this_location_matters": "Swallows the head-swap error and silently reports Ok to the caller."
        }
      ]
    }
  ],
  "dismissed_concerns": []
}
```"#;

// ---------------------------------------------------------------------------
// Stage Table Definitions
// ---------------------------------------------------------------------------

pub static ANALYSIS_STAGES: &[AnalysisStage] = &[
    AnalysisStage {
        name: "goal",
        short: "Goal & Rules",
        instruction: STAGE_GOAL_INSTRUCTION,
        guides: &[],
        uses_commit_log: true,
        optional: false,
        wants_series_context: true,
    },
    AnalysisStage {
        name: "implementation",
        short: "Implementation",
        instruction: STAGE_IMPLEMENTATION_INSTRUCTION,
        guides: &[],
        uses_commit_log: true,
        optional: false,
        wants_series_context: true,
    },
    AnalysisStage {
        name: "execution-flow",
        short: "Flow & Faults",
        instruction: STAGE_EXECUTION_FLOW_INSTRUCTION,
        guides: &[],
        uses_commit_log: false,
        optional: false,
        wants_series_context: false,
    },
    AnalysisStage {
        name: "storage-formats",
        short: "Storage & Formats",
        instruction: STAGE_STORAGE_FORMATS_INSTRUCTION,
        guides: &[],
        uses_commit_log: false,
        optional: true,
        wants_series_context: false,
    },
    AnalysisStage {
        name: "dax-memory",
        short: "DAX & Memory",
        instruction: STAGE_DAX_MEMORY_INSTRUCTION,
        guides: &[],
        uses_commit_log: false,
        optional: true,
        wants_series_context: false,
    },
    AnalysisStage {
        name: "concurrency-sim",
        short: "Concurrency & Sim",
        instruction: STAGE_CONCURRENCY_SIM_INSTRUCTION,
        guides: &[],
        uses_commit_log: false,
        optional: true,
        wants_series_context: false,
    },
    AnalysisStage {
        name: "security-boundary",
        short: "Security & KMS",
        instruction: STAGE_SECURITY_BOUNDARY_INSTRUCTION,
        guides: &["security-audit.md"],
        uses_commit_log: false,
        optional: true,
        wants_series_context: false,
    },
];

pub static DEDUPLICATION: ConsolidationStage = ConsolidationStage {
    name: "deduplication",
    short: "Deduplication",
    wants_series_context: false,
};

pub static VERIFICATION: ConsolidationStage = ConsolidationStage {
    name: "verification",
    short: "Verification",
    wants_series_context: true,
};

pub static POST_VERIFICATION: ConsolidationStage = ConsolidationStage {
    name: "post-verification",
    short: "Post-Verification",
    wants_series_context: true,
};

pub static REPORT: ConsolidationStage = ConsolidationStage {
    name: "report",
    short: "Report Generation",
    wants_series_context: false,
};

pub static CONSOLIDATION_STAGES: &[&ConsolidationStage] =
    &[&DEDUPLICATION, &VERIFICATION, &POST_VERIFICATION, &REPORT];

fn series_context_placeholder(wants: bool) -> &'static str {
    if wants {
        SERIES_CONTEXT_PLACEHOLDER
    } else {
        ""
    }
}

fn with_series_context(
    template: PromptTemplate<CladefsPatchReviewState>,
    wants: bool,
) -> PromptTemplate<CladefsPatchReviewState> {
    if !wants {
        return template;
    }
    template.with_var("follow_up_series_section", |s: &ReviewState| {
        s.follow_up_series_context
            .as_ref()
            .map(|ctx| format!("\n\n{}", ctx))
            .unwrap_or_default()
    })
}

pub fn analysis_stage_by_name(name: &str) -> Option<&'static AnalysisStage> {
    let normalized = normalize_stage_name(name);
    ANALYSIS_STAGES.iter().find(|s| s.name == normalized)
}

pub fn consolidation_stage_by_name(name: &str) -> Option<&'static ConsolidationStage> {
    let normalized = normalize_stage_name(name);
    if VERIFICATION_STAGE_NAMES.contains(&normalized.as_str()) {
        return Some(&VERIFICATION);
    }
    if POST_VERIFICATION_STAGE_NAMES.contains(&normalized.as_str()) {
        return Some(&POST_VERIFICATION);
    }
    CONSOLIDATION_STAGES
        .iter()
        .copied()
        .find(|s| s.name == normalized)
}

pub fn stage_short_label(name: &str) -> Option<&'static str> {
    if let Some(def) = analysis_stage_by_name(name) {
        return Some(def.short);
    }
    if normalize_stage_name(name) == COMBINED_ANALYSIS_STAGE_NAME {
        return Some(COMBINED_ANALYSIS_SHORT_LABEL);
    }
    if crate::workflows::prior_feedback::is_prior_feedback_stage_name(name) {
        return Some(crate::workflows::prior_feedback::PRIOR_FEEDBACK_SHORT_LABEL);
    }
    if crate::workflows::prior_attribution::is_prior_attribution_stage_name(name) {
        return Some(crate::workflows::prior_attribution::PRIOR_ATTRIBUTION_SHORT_LABEL);
    }
    if let Some(s) = consolidation_stage_by_name(name) {
        return Some(s.short);
    }
    match normalize_stage_name(name).as_str() {
        "planning" => Some("Planning"),
        "pre-screen" => Some("Pre-Screen"),
        "summary" => Some("Change Summary"),
        _ => None,
    }
}

pub fn is_stage_exclusive_guide(name: &str) -> bool {
    ANALYSIS_STAGES
        .iter()
        .flat_map(|def| def.guides)
        .any(|guide| guide.rsplit('/').next() == Some(name))
}

pub fn is_known_stage(name: &str) -> bool {
    let normalized = normalize_stage_name(name);
    analysis_stage_by_name(&normalized).is_some()
        || normalized == COMBINED_ANALYSIS_STAGE_NAME
        || crate::workflows::prior_feedback::is_prior_feedback_stage_name(&normalized)
        || crate::workflows::prior_attribution::is_prior_attribution_stage_name(&normalized)
        || consolidation_stage_by_name(&normalized).is_some()
        || matches!(normalized.as_str(), "pre-screen" | "planning")
}

// ---------------------------------------------------------------------------
// Validators and Helpers
// ---------------------------------------------------------------------------

fn validate_concerns_output(
    output: &StageConcernsOutput,
    _state: &CladefsPatchReviewState,
) -> Result<(), String> {
    let mut errors = Vec::new();
    for (idx, concern) in output.concerns.iter().enumerate() {
        let Some(obj) = concern.as_object() else {
            errors.push(format!("concerns[{idx}] must be a JSON object."));
            continue;
        };
        let has_type = obj
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        let has_desc = obj
            .get("description")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        let has_reasoning = obj
            .get("reasoning")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        if !has_type || !has_desc || !has_reasoning {
            errors.push(format!(
                "concerns[{idx}] must have non-empty 'type', 'description', and 'reasoning' strings."
            ));
        }
        if !obj.get("preexisting").is_some_and(Value::is_boolean) {
            errors.push(format!(
                "concerns[{idx}] must have a boolean 'preexisting' field (true or false)."
            ));
        }
        let Some(locations) = obj.get("locations").and_then(Value::as_array) else {
            errors.push(format!("concerns[{idx}] must have a 'locations' array."));
            continue;
        };
        errors.extend(validate_locations_side(locations, "concerns", idx).err());
    }

    for (idx, dismissed) in output.dismissed_concerns.iter().enumerate() {
        let Some(obj) = dismissed.as_object() else {
            errors.push(format!("dismissed_concerns[{idx}] must be a JSON object."));
            continue;
        };
        let has_type = obj
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        let has_desc = obj
            .get("description")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        let has_reasoning = obj
            .get("reasoning")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        if !has_type || !has_desc || !has_reasoning {
            errors.push(format!(
                "dismissed_concerns[{idx}] must have non-empty 'type', 'description', and 'reasoning' strings."
            ));
        }
        if let Some(locations) = obj.get("locations").and_then(Value::as_array) {
            errors.extend(validate_locations_side(locations, "dismissed_concerns", idx).err());
        }
        if !has_valid_proof_location(dismissed) {
            errors.push(format!(
                "dismissed_concerns[{idx}] must include at least one entry in 'locations' with non-empty 'file', 'function_or_symbol', valid 'side' ('PARENT' or 'REVISION'), and verbatim disproving 'code_snippet' proving the candidate concern cannot occur. If you do not have concrete code proof, move the candidate issue to 'concerns' instead."
            ));
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(" "))
    }
}

fn format_concerns_feedback(violation: &str) -> String {
    format!(
        "\n\nPrevious attempt was rejected: {}. You MUST return ONLY a JSON object containing 'concerns' and 'dismissed_concerns' arrays. If there are none, return `{{\"concerns\": [], \"dismissed_concerns\": []}}`.",
        violation
    )
}

fn validate_inline_format(content: &str, _state: &CladefsPatchReviewState) -> Result<(), String> {
    if content.lines().any(|l| l.trim_start().starts_with("```")) {
        return Err(
            "The output contains Markdown code blocks ('```'). Use plain text with '> ' anchors as per `inline-template.md`."
                .to_string(),
        );
    }
    if !content.lines().any(|l| l.trim_start().starts_with('>')) {
        return Err(
            "The output does not quote any code context using '> '. Follow `inline-template.md`."
                .to_string(),
        );
    }
    let has_commit_header = content.lines().take(20).any(|l| {
        let low = l.trim_start().to_lowercase();
        low.starts_with("commit:") || low.starts_with("commit ")
    });
    if !has_commit_header {
        return Err(
            "The output is missing the 'Commit: <sha> — <subject>' header from `inline-template.md`."
                .to_string(),
        );
    }
    Ok(())
}

fn format_inline_feedback(violation: &str) -> String {
    format!(
        "\n\nPrevious attempt was rejected: {}. Follow `inline-template.md` with a Commit header and '> ' quoted anchor lines.",
        violation
    )
}

// ---------------------------------------------------------------------------
// Stage Builders
// ---------------------------------------------------------------------------

pub fn validate_cladefs_planning_output_with_effort(
    out: &PlanningOutput,
    _state: &CladefsPatchReviewState,
) -> Result<(), String> {
    validate_planning_stage_efforts(analysis_stage_by_name, out)
}

pub fn planning_stage() -> Stage<CladefsPatchReviewState, PlanningOutput> {
    planning_stage_with_effort(0.0, None)
}

pub fn planning_stage_with_effort(
    temperature: f32,
    effort: Option<crate::ai::EffortMode>,
) -> Stage<CladefsPatchReviewState, PlanningOutput> {
    let dynamic_effort = effort == Some(crate::ai::EffortMode::Dynamic);
    let optional_stages: Vec<&'static str> = ANALYSIS_STAGES
        .iter()
        .filter(|d| d.optional)
        .map(|d| d.name)
        .collect();

    let (user_prompt, output_format) = if dynamic_effort {
        let stage_efforts_schema = build_stage_efforts_schema(ANALYSIS_STAGES);
        (
            r#"Analyze the provided CladeFS patch and determine:
1. Which of the following optional review stages (each covering an orthogonal class of CladeFS defects) are relevant and should be executed:
- storage-formats: Frozen format families & storage/fxfs ratchets (`formats/`, `Bucket::ratchet()`), WAL & shared fast WAL durability/reclaim/takeover, collector/GC fencing, multi-bucket mirrors, TLA+ specs, and direct I/O (`O_DIRECT`/`F_NOCACHE`)
- dax-memory: DAX windows (`virtio_extent`, `F_DISK`/`F_PMEM_WINDOW`/`F_DAX`, `uffd`, `export_dax`, `cladefs_gofer`), physical memory arenas/slabs/quarantine/eviction tokens, wedged VM vs host-service `SIGKILL` isolation, memory/disk governors, footprint ledger, and Firecracker/`libmachine`/`machined` lifecycle
- concurrency-sim: Lock ordering, locks across `.await`, blocking I/O on async workers, `SIGTERM` drain/cancellation, and MadSim determinism (process-wide statics, `large_futures` stack overflow, `process::exit`, wall-clock flakiness)
- security-boundary: Untrusted wire/virtio/peer/disk/SQL decoding (`cladefs_wire`, `virtio_extent`, `local_cell::untrusted`, `sqlite_cladefs*`), per-tenant encryption (`extent_keys` KEK/DEK/owner preservation, cross-tenant head checks), and `unsafe` / `io_uring` / `ublk` buffer lifetimes

CRITICAL: Always err on the side of running more stages. Stages not listed above (goal, implementation, execution-flow) always run and should not be included in relevant_stages.

2. The reasoning effort ("medium" or "high") in stage_efforts for each stage that will run (goal, implementation, execution-flow, plus each stage selected in relevant_stages).

Respond with ONLY a JSON object, no other text. Example:
```json
{"relevant_stages": ["storage-formats", "dax-memory", "concurrency-sim", "security-boundary"], "stage_efforts": {"goal": "medium", "implementation": "high", "execution-flow": "high", "storage-formats": "high", "dax-memory": "high", "concurrency-sim": "high", "security-boundary": "medium"}}
```"#,
            OutputFormat::json_with_schema(json!({
                "type": "object",
                "properties": {
                    "relevant_stages": {
                        "type": "array",
                        "items": {
                            "type": "string",
                            "enum": optional_stages,
                        }
                    },
                    "stage_efforts": stage_efforts_schema
                },
                "required": ["relevant_stages", "stage_efforts"]
            }))
            .with_validator(validate_cladefs_planning_output_with_effort)
            .with_feedback_formatter(format_planning_feedback),
        )
    } else {
        (
            r#"Analyze the provided CladeFS patch and determine which of the following optional review stages are relevant:
- storage-formats: Frozen format families & storage/fxfs ratchets (`formats/`, `Bucket::ratchet()`), WAL & shared fast WAL durability/reclaim/takeover, collector/GC fencing, multi-bucket mirrors, TLA+ specs, and direct I/O (`O_DIRECT`/`F_NOCACHE`)
- dax-memory: DAX windows (`virtio_extent`, `F_DISK`/`F_PMEM_WINDOW`/`F_DAX`, `uffd`, `export_dax`, `cladefs_gofer`), physical memory arenas/slabs/quarantine/eviction tokens, wedged VM vs host-service `SIGKILL` isolation, memory/disk governors, footprint ledger, and Firecracker/`libmachine`/`machined` lifecycle
- concurrency-sim: Lock ordering, locks across `.await`, blocking I/O on async workers, `SIGTERM` drain/cancellation, and MadSim determinism (process-wide statics, `large_futures` stack overflow, `process::exit`, wall-clock flakiness)
- security-boundary: Untrusted wire/virtio/peer/disk/SQL decoding (`cladefs_wire`, `virtio_extent`, `local_cell::untrusted`, `sqlite_cladefs*`), per-tenant encryption (`extent_keys` KEK/DEK/owner preservation, cross-tenant head checks), and `unsafe` / `io_uring` / `ublk` buffer lifetimes

CRITICAL: Always err on the side of running more stages. Stages not listed above (goal, implementation, execution-flow) always run and should not be included in your answer.

Respond with ONLY a JSON object, no other text. Example:
```json
{"relevant_stages": ["storage-formats", "concurrency-sim"]}
```"#,
            OutputFormat::json_with_schema(json!({
                "type": "object",
                "properties": {
                    "relevant_stages": {
                        "type": "array",
                        "items": {
                            "type": "string",
                            "enum": optional_stages,
                        }
                    }
                },
                "required": ["relevant_stages"]
            })),
        )
    };

    let user_template = PromptTemplate::<CladefsPatchReviewState>::new(user_prompt);
    Stage::builder("planning")
        .system_prompt(cladefs_system_prompt(true))
        .user_prompt(user_template)
        .output_format(output_format)
        .policy(StagePolicy {
            tools: ToolScope::None,
            max_turns: 1,
            temperature,
            reasoning_effort: effort.map(crate::ai::EffortMode::lightweight_stage_effort),
            ..Default::default()
        })
        .skip_if(|s| s.cheap_mode || s.manual_stages.is_some())
        .reduce(move |state, out: PlanningOutput| {
            apply_planning_stage_output(
                ANALYSIS_STAGES,
                analysis_stage_by_name,
                dynamic_effort,
                out,
                &mut state.planned_stages,
                &mut state.planned_efforts,
            );
        })
        .build()
}

fn analysis_stage(
    def: &'static AnalysisStage,
    max_turns: usize,
    temperature: f32,
    reasoning_effort: Option<crate::ai::ReasoningEffort>,
) -> Box<dyn ExecutableStage<CladefsPatchReviewState>> {
    let guide_markers = if def.guides.is_empty() {
        String::new()
    } else {
        let mut s = String::from("\n\n<stage_guidelines>\n");
        for guide in def.guides {
            s.push_str(&format!("@include(\"{guide}\")\n"));
        }
        s.push_str("</stage_guidelines>");
        s
    };
    let mut user_template = PromptTemplate::<CladefsPatchReviewState>::new(format!(
        "{}{}\n\n{}{}",
        def.instruction,
        guide_markers,
        STAGE_JSON_SCHEMA_EXAMPLE,
        series_context_placeholder(def.wants_series_context)
    ));
    for guide in def.guides {
        user_template = user_template.include_file(*guide);
    }
    let user_template = with_series_context(user_template, def.wants_series_context);

    Box::new(
        Stage::builder(def.name)
            .system_prompt(cladefs_system_prompt(def.uses_commit_log))
            .user_prompt(user_template)
            .output_format(
                OutputFormat::json()
                    .with_validator(validate_concerns_output)
                    .with_feedback_formatter(format_concerns_feedback),
            )
            .policy(StagePolicy {
                tools: ToolScope::All,
                max_turns,
                temperature,
                reasoning_effort,
                ..Default::default()
            })
            .reduce(move |state: &mut ReviewState, out: StageConcernsOutput| {
                let prompts = collect_stage_prompts(&state.selected_guides, def.guides);
                append_stage_items_with_prompts(
                    &mut state.all_concerns,
                    &out.concerns,
                    def.name,
                    "General",
                    &prompts,
                );
                append_stage_dismissed_concerns_with_prompts(
                    &mut state.all_dismissed_concerns,
                    &out.dismissed_concerns,
                    def.name,
                    &prompts,
                );
            })
            .build(),
    )
}

pub fn resolve_analysis_stages_with_options(
    state: &CladefsPatchReviewState,
    max_turns: usize,
    temperature: f32,
) -> Vec<Box<dyn ExecutableStage<CladefsPatchReviewState>>> {
    let selected_stages: Vec<String> = if let Some(ref manual) = state.manual_stages {
        manual.clone()
    } else if !state.planned_stages.is_empty() {
        state.planned_stages.clone()
    } else {
        ANALYSIS_STAGES.iter().map(|d| d.name.to_string()).collect()
    };

    let mut include_prior_feedback = state.manual_stages.is_none();
    let mut use_combined = state.cheap_mode;
    let mut selected_defs = Vec::new();
    for name in selected_stages {
        if crate::workflows::prior_feedback::is_prior_feedback_stage_name(&name) {
            include_prior_feedback = true;
            continue;
        }
        if normalize_stage_name(&name) == COMBINED_ANALYSIS_STAGE_NAME {
            use_combined = true;
            for def in ANALYSIS_STAGES {
                if !selected_defs
                    .iter()
                    .any(|d: &&AnalysisStage| d.name == def.name)
                {
                    selected_defs.push(def);
                }
            }
            continue;
        }
        match analysis_stage_by_name(&name) {
            Some(def) => {
                if !selected_defs
                    .iter()
                    .any(|d: &&AnalysisStage| d.name == def.name)
                {
                    selected_defs.push(def);
                }
            }
            None => tracing::warn!("Ignoring unknown cladefs review stage {:?}", name),
        }
    }

    let mut stages = Vec::new();
    if use_combined {
        if !selected_defs.is_empty() {
            let effort = resolve_combined_stage_effort(state);
            stages.push(build_combined_analysis_stage(
                selected_defs,
                cladefs_system_prompt,
                STAGE_JSON_SCHEMA_EXAMPLE,
                false,
                validate_concerns_output,
                format_concerns_feedback,
                max_turns,
                temperature,
                effort,
            ));
        }
    } else {
        for def in selected_defs {
            let effort = resolve_stage_effort(state, def.name);
            stages.push(analysis_stage(def, max_turns, temperature, effort));
        }
    }
    if include_prior_feedback {
        let prior_effort = resolve_stage_effort(
            state,
            crate::workflows::prior_feedback::PRIOR_FEEDBACK_STAGE_NAME,
        );
        stages.extend(
            crate::workflows::prior_feedback::build_prior_feedback_stages(
                state,
                || cladefs_system_prompt(true),
                max_turns,
                temperature,
                prior_effort,
            ),
        );
    }
    stages
}

/// CladeFS inputs of the shared verification shard stage.
pub static CLADEFS_VERIFICATION_PROFILE:
    crate::workflows::verification_shards::VerificationShardProfile =
    crate::workflows::verification_shards::VerificationShardProfile {
        stage_name: "verification",
        instruction: STAGE_VERIFICATION_INSTRUCTION,
        problem_rule: r#""problem" (a short naming string under 80 characters starting with a CladeFS crate/subsystem prefix like 'cladefsd:', 'bucket_cell:', 'local_cell:', 'cladefs_core:', 'virtio_extent:', 'extent_keys:', 'libmachine:', 'machined:', 'sqlite_cladefs:', 'formats:', NEVER using backquotes, using fn_name() format for functions, describing the root cause)"#,
        example_output: "",
        wants_series_context: true,
        commit_log_in_user_prompt: false,
        allow_direct_concern_dismissal: false,
        system_prompt: cladefs_system_prompt,
        stage_lookup: analysis_stage_by_name,
    };

pub fn resolve_verification_stages_with_options(
    state: &CladefsPatchReviewState,
    max_turns: usize,
    temperature: f32,
) -> Vec<Box<dyn ExecutableStage<CladefsPatchReviewState>>> {
    crate::workflows::verification_shards::resolve_verification_stages(
        &CLADEFS_VERIFICATION_PROFILE,
        state,
        max_turns,
        temperature,
    )
}

pub fn post_verification_stage_with_effort(
    stage_name: &'static str,
    batch: Vec<Value>,
    max_turns: usize,
    temperature: f32,
    effort: Option<crate::ai::EffortMode>,
) -> Stage<CladefsPatchReviewState, PostVerificationOutput> {
    let candidate_json = render_items_with_untrusted_prior_context(&batch);
    let batch_for_prompts = batch.clone();
    let batch_for_validate = batch.clone();
    let batch_for_reduce = batch;
    let series_context = series_context_placeholder(POST_VERIFICATION.wants_series_context);
    let user_template = with_series_context(
        PromptTemplate::<CladefsPatchReviewState>::new(format!(
            r#"{STAGE_POST_VERIFICATION_INSTRUCTION}

<false_positive_guide>
@include("false-positive-guide.md")
</false_positive_guide>

<severity_guidelines>
@include("severity.md")
</severity_guidelines>@includes

CRITICAL REVIEW DIRECTIVE: To dismiss a candidate issue as a false positive, you must find concrete evidence in the code proving the issue is invalid and quote that disproving code in `dismissed_concerns[].locations`. If you cannot find concrete proof of safety, validate and report the finding in `findings`.{series_context}

Inconclusive Concern(s) to Verify:
{{{{candidate_inconclusive_concerns}}}}

Return ONLY a JSON object with 'findings' and 'dismissed_concerns' arrays. Every candidate in this batch MUST be accounted for in either 'findings' or 'dismissed_concerns'.
- LINEAGE REQUIREMENT ('source_ids'): Every object in 'findings' and 'dismissed_concerns' MUST include a non-empty "source_ids" array listing the exact candidate "I*" ID(s) from this batch that it resolves.
- Each object in 'findings' MUST use: "source_ids", "problem" (under 80 chars, starting with a CladeFS crate/subsystem prefix like 'cladefsd:', 'bucket_cell:', 'local_cell:', 'virtio_extent:', 'extent_keys:', 'machined:', NEVER using backquotes), "severity" (Low, Medium, High, Critical, or Unknown), "severity_explanation", "preexisting" (boolean), and "locations" (array with file, function_or_symbol, line, code_snippet, side, why_this_location_matters).
- Each object in 'dismissed_concerns' MUST use: "source_ids", "description", "reasoning", and "locations" (quoting verbatim disproving code)."#
        ))
        .include_file("false-positive-guide.md")
        .include_file("severity.md")
        .include_files_from_state(move |s: &ReviewState| {
            extra_prompt_paths_for_items(
                &s.selected_guides,
                &batch_for_prompts,
                analysis_stage_by_name,
            )
        }),
        POST_VERIFICATION.wants_series_context,
    )
    .with_var("candidate_inconclusive_concerns", move |_: &ReviewState| {
        candidate_json.clone()
    });

    Stage::builder(stage_name)
        .system_prompt(cladefs_system_prompt(true))
        .user_prompt(user_template)
        .output_format(
            OutputFormat::json()
                .with_validator(move |out: &PostVerificationOutput, _: &ReviewState| {
                    validate_post_verification_batch_items(out, &batch_for_validate)
                })
                .with_feedback_formatter(format_post_verification_feedback),
        )
        .policy(StagePolicy {
            tools: ToolScope::All,
            max_turns,
            temperature,
            reasoning_effort: effort.map(crate::ai::EffortMode::verification_stage_effort),
            ..Default::default()
        })
        .reduce(move |state, out: PostVerificationOutput| {
            apply_post_verification_stage_output(
                state,
                stage_name,
                &batch_for_reduce,
                out,
                analysis_stage_by_name,
            );
        })
        .build()
}

pub fn resolve_post_verification_stages_with_options(
    state: &CladefsPatchReviewState,
    max_turns: usize,
    temperature: f32,
) -> Vec<Box<dyn ExecutableStage<CladefsPatchReviewState>>> {
    let effort = state.effort;
    let batches = batch_inconclusive_concerns_by_severity(&state.inconclusive_concerns);
    batches
        .into_iter()
        .enumerate()
        .map(|(idx, batch)| {
            let stage_name = POST_VERIFICATION_STAGE_NAMES[idx];
            Box::new(post_verification_stage_with_effort(
                stage_name,
                batch,
                max_turns,
                temperature,
                effort,
            )) as Box<dyn ExecutableStage<CladefsPatchReviewState>>
        })
        .collect()
}

pub fn report_stage_with_effort(
    max_turns: usize,
    temperature: f32,
    effort: Option<crate::ai::EffortMode>,
) -> Stage<CladefsPatchReviewState, String> {
    Stage::builder(REPORT.name)
        .system_prompt(cladefs_system_prompt(true))
        .user_prompt(
            PromptTemplate::<CladefsPatchReviewState>::new(format!(
                r#"{STAGE_REPORT_INSTRUCTION}

<report_template>
@include("inline-template.md")
</report_template>

Findings:
{{{{findings}}}}

Return raw text output, not JSON."#
            ))
            .include_file("inline-template.md")
            .with_var("findings", |s: &ReviewState| {
                crate::workflows::prior_attribution::report_findings_json(&s.findings)
            }),
        )
        .output_format(OutputFormat::text_with_validator(
            validate_inline_format,
            format_inline_feedback,
        ))
        .policy(StagePolicy {
            tools: ToolScope::All,
            max_turns,
            temperature,
            reasoning_effort: effort.map(crate::ai::EffortMode::report_stage_effort),
            recitation_policy: RecitationPolicy::FallbackToFreeForm {
                reminder: "CRITICAL OVERRIDE: Do NOT quote full diff hunks. Start with 'Commit: <sha> — <subject>', write the summary, and include only 1-2 short '> ' anchor lines per finding.".to_string(),
            },
            ..Default::default()
        })
        .skip_if(|s| s.skip_report || s.findings.is_empty())
        .reduce(|state, out: String| {
            state.review_inline = out;
        })
        .build()
}

// ---------------------------------------------------------------------------
// Complete CladeFS Review Workflow Graph
// ---------------------------------------------------------------------------

pub fn build_cladefs_patch_review_workflow() -> Workflow<CladefsPatchReviewState> {
    build_cladefs_patch_review_workflow_with_options(20, 0.0)
}

pub fn build_cladefs_patch_review_workflow_with_options(
    max_turns: usize,
    temperature: f32,
) -> Workflow<CladefsPatchReviewState> {
    build_cladefs_patch_review_workflow_with_effort(max_turns, temperature, None)
}

pub fn build_cladefs_patch_review_workflow_with_effort(
    max_turns: usize,
    temperature: f32,
    effort: Option<crate::ai::EffortMode>,
) -> Workflow<CladefsPatchReviewState> {
    let stage_max_turns = max_turns.min(20);
    Workflow::builder("cladefs_patch_review")
        .dynamic_parallel(
            planning_stage_with_effort(temperature, effort),
            move |state| resolve_analysis_stages_with_options(state, stage_max_turns, temperature),
            ParallelPolicy::BestEffort,
        )
        .early_exit_if(
            |s| s.all_concerns.is_empty() && s.all_dismissed_concerns.is_empty(),
            "No concerns or dismissed concerns raised in initial analysis stages",
        )
        .dynamic_parallel(
            deduplication_stage_with_effort(temperature, effort),
            move |state| {
                resolve_verification_stages_with_options(state, stage_max_turns, temperature)
            },
            ParallelPolicy::FailFast,
        )
        .resolved_parallel(
            move |state| {
                resolve_post_verification_stages_with_options(state, stage_max_turns, temperature)
            },
            ParallelPolicy::BestEffort,
        )
        .early_exit_if(
            |s| s.findings.is_empty(),
            "No findings validated in verification stages",
        )
        .resolved_parallel(
            move |state| {
                crate::workflows::prior_attribution::resolve_prior_attribution_stages(
                    state,
                    temperature,
                )
            },
            ParallelPolicy::FailFast,
        )
        .stage(report_stage_with_effort(
            stage_max_turns,
            temperature,
            effort,
        ))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cladefs_analysis_stages_table() {
        assert_eq!(ANALYSIS_STAGES.len(), 7);
        let names: Vec<&str> = ANALYSIS_STAGES.iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            vec![
                "goal",
                "implementation",
                "execution-flow",
                "storage-formats",
                "dax-memory",
                "concurrency-sim",
                "security-boundary",
            ]
        );
        assert!(!analysis_stage_by_name("goal").unwrap().optional);
        assert!(!analysis_stage_by_name("implementation").unwrap().optional);
        assert!(!analysis_stage_by_name("execution-flow").unwrap().optional);
        assert!(analysis_stage_by_name("storage-formats").unwrap().optional);
        assert!(analysis_stage_by_name("dax-memory").unwrap().optional);
        assert!(analysis_stage_by_name("concurrency-sim").unwrap().optional);
        assert!(analysis_stage_by_name("security-boundary").unwrap().optional);
    }

    #[test]
    fn test_cladefs_inline_format_validation() {
        let state = CladefsPatchReviewState::default();
        let valid = "Commit: abc1234 — Fix DAX fault\nSummary: One high finding.\n\n> map_zero();\nMaps zero over live page.\n";
        assert!(validate_inline_format(valid, &state).is_ok());
    }
}
