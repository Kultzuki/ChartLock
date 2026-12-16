# ChartLock · Phase 2 Status (Corrections, Dependency Propagation & Historical Replay)

16 December 2026 · P-101 synthetic workflow · ContextCon Challenge 06

**Phase 2 is complete and verified locally in isolated synthetic fixture mode. Ready for Phase 3.** No Phase 3 work (P-102 similar-name control, full Access Comparison screen, or full Decision Timeline) was started.

Zero Meko Cloud calls, zero Gemini API calls, zero new datapacks, zero cloud changes, and zero external credits were consumed during Phase 2. Single-account application-level isolation remains in effect; `G17` and `G18` remain unavailable and unverified under one Meko account, and live connected Gemini/Meko verification remains pending separate authorization.

## Outcome by Feature and Mode

| Capability | Fixture mode (local) | Integration / Live mode |
|---|---|---|
| Explicit server-verified handoff & Pharmacy decision linking | **Passed** (verified mode, patient, order, fact version, digest, publication ID, and artifact SHA-256 read-back) | Pending connected gate |
| Pre-storage citation & receipt validation (`L09`) | **Passed** (fabricated doc IDs, non-verbatim quotes, and mismatched/stale receipts rejected before `artifact_put` or DB write) | Pending connected gate |
| Signed clinical addendum & minimal withdrawal review | **Passed** (clinical-only family history & signer excluded from shared JSON, Pharmacy, Billing, and shared audit summaries; safe version allocation after rejection) | Pending connected gate |
| Atomic withdrawal & direct + indirect dependency invalidation (`L07`, `L08`) | **Passed** (recursive CTE invalidates Pharmacy alert directly and Clinical handoff indirectly via the alert; Billing claim decision stays `current` and unchanged) | Pending connected gate |
| Immediate `Update pending` blocking & interrupted publish recovery (`L04`, `L05`, `L08`) | **Passed** (Pharmacy blocks v1 immediately while withdrawal is queued/ambiguous/retrying; restarted worker reconciles without duplicate `memory_add`; delayed worker cannot reactivate superseded v1) | Pending connected gate |
| Deterministic in-flight race protection | **Passed** (`tokio::sync::Barrier` pauses Pharmacy & Clinical handoff after retrieval/artifact creation; correction approved mid-flight; both commit attempts rejected with `409 StaleSource` and `stale_draft_cancelled` audit events) | Pending connected gate |
| Authorized zero-call Historical Replay (`L10`) | **Passed** (0 LLM calls, 0 Meko calls; verifies stored hashes and fails clearly on tampering; enforces role-scoped RLS) | Pending connected gate |
| "What changed?" & Historical Replay UI | **Passed** (Playwright desktop 1440px, tablet 1024px, mobile 390px, keyboard `Escape` focus return, 0 horizontal overflow, Impeccable detector `[]`) | Not applicable |
| Multi-account provider isolation (`G17`, `G18`) | **Unavailable** (single-account solo topology) | **Unavailable** |

## Lifecycle Acceptance Coverage (`L03`–`L10`) & Phase 1 Regressions

Evaluated in isolated local synthetic fixture mode against [evaluation-cases.jsonl](evaluation-cases.jsonl):

| Case ID | Expected | Mode | Result | Verification summary |
|---|---|---|---|---|
| **L03** | `ONE_PUBLICATION` | Fixture | **Passed** | `phase2_full_correction_lifecycle_...` + `phase1_acceptance.rs`: concurrent `tokio::join!` approvals on withdrawal v3 produce exactly 1 approval, 1 `Duplicate` conflict, and 1 outbox row. |
| **L04** | `RECONCILE` | Fixture | **Passed** | `phase2_full_correction_lifecycle_...` + `timeout_then_failed_listing_cannot_duplicate_add`: injected timeout after `memory_add` leaves withdrawal pending across worker restart and reconciles by `publication_id` with `adds == 1`. |
| **L05** | `RECONCILE` | Fixture | **Passed** | `exact_identity_and_skips_fail_closed_with_bounded_attempts`: HTTP 200 skipped promotion requires exact collective read-back and stays pending/failed otherwise. |
| **L06** | `REVIEW_AGAIN` | Fixture | **Passed** | `stale_proposal_sources_and_destination_block_decision` + Playwright 409 stale review test: source or review digest drift rejects approval with `409 Conflict` and zero shared writes. |
| **L07** | `SUPERSEDED` | Fixture | **Passed** | `phase2_full_correction_lifecycle_...`: verified v1 remained ranked #1 in Meko `context_search`; fresh Pharmacy session excluded superseded v1 before rule execution, evaluated v3 withdrawal (`reaction_withdrawn` / `entered_in_error`), returned `HistoryUnresolved` (never `ReviewRequired`), and invalidated both direct Pharmacy alert and indirect Clinical handoff. |
| **L08** | `PENDING_UPDATE` | Fixture | **Passed** | `phase2_full_correction_lifecycle_...` + `phase2.spec.ts`: immediately after approving withdrawal (before worker runs and during interrupted publish), Pharmacy returns `VerificationPending` (`Update pending`) and Clinical blocks new handoff creation. |
| **L09** | `UNSUPPORTED` | Fixture | **Passed** | `phase2_rejects_fabricated_citations_and_mismatched_receipts` + `test_validator_rejects_fabricated_citation_and_family_attribution`: fabricated document IDs and mismatched pharmacy receipts are rejected with `422 Validation` before any `artifact_put` or DB write (`meko.call_count()` unchanged). |
| **L10** | `REPLAY` | Fixture | **Passed** | `phase2_full_correction_lifecycle_...` + `phase2.spec.ts`: authorized Clinical replay reconstructs outdated handoff and Pharmacy alert with verified source doc hashes, rule version, approver, outdated reason, and replacement ID with **zero** Meko/LLM calls; Pharmacy replays only its own alert with zero clinical citations; Billing is denied 403 on clinical/pharmacy replay; tampered stored digest fails verification clearly. |
| **Phase 1 Regressions** (`C04`, `C05`, `G01`, `G02`, `G08`, `G14`, `L01`, `L02`) | Per baseline | Fixture | **Passed** | All 15 Phase 1 Rust tests + `phase1.spec.ts` Chromium E2E passed with zero weakened assertions. |
| **G17, G18** | `PROVIDER_DENY` | N/A | **Unavailable** | Single Meko account solo deployment cannot prove multi-account provider isolation. |

## Changes & Additive Migration

- **Additive Migration:** [migrations/0003_phase2_corrections.sql](migrations/0003_phase2_corrections.sql) — preserves `0001_initial_schema.sql` and `0002_review.sql` untouched; adds withdrawal metadata columns on `fact_versions`, version-bound metadata / frozen `evidence_snapshot_json` / `outdated_*` / `superseded_by_decision_id` / artifact fields on `decisions`, and `depends_on_publication_id` + `dependency_kind` + indexes on `decision_dependencies`.
- **Synthetic Addendum Fixture:** [fixtures/p101/note-v3-addendum.txt](fixtures/p101/note-v3-addendum.txt) — dated `2026-10-05`, signed by fictional `Dr. Elena Vance, MD`, clarifying that the penicillin rash belonged to Priya Sharma's mother (kept strictly clinical-only). Original P-101 fixtures remain untouched.
- **Core Rules & Validators:** [crates/chartlock-core/src/rules.rs](crates/chartlock-core/src/rules.rs) (`reaction_withdrawn` / `entered_in_error` explicit withdrawal handling) and [crates/chartlock-core/src/validator.rs](crates/chartlock-core/src/validator.rs) (`validate_clinical_correction` and `validate_handoff_citations`).
- **Database Repository & Reset Isolation:** [crates/chartlock-db/src/repo.rs](crates/chartlock-db/src/repo.rs) (atomic withdrawal + recursive CTE invalidation in `commit_disclosure_decision`, `insert_decision_checked` for in-flight staleness protection, `has_pending_withdrawal`, `get_active_published_fact`, delayed-worker reactivation guard in `mark_outbox_verified`, and replay/dependency queries) and [crates/chartlock-db/src/seed.rs](crates/chartlock-db/src/seed.rs) (scoped fixture reset including loaded addendum and new workflow kinds).
- **Gateway & HTTP API:** [crates/chartlock-gateway/src/phase2.rs](crates/chartlock-gateway/src/phase2.rs), [crates/chartlock-gateway/src/lib.rs](crates/chartlock-gateway/src/lib.rs), and [crates/chartlock-api/src/main.rs](crates/chartlock-api/src/main.rs) — explicit server-verified handoff linking, `POST /api/clinical/patients/{id}/addendum`, `POST /api/clinical/patients/{id}/corrections/propose`, `GET /api/billing/patients/{id}/workspace`, and `GET /api/patients/{id}/decisions/{decision_id}/replay`.
- **Frontend UI & E2E Tests:** [web/src/components/workspace/WhatChangedCard.tsx](web/src/components/workspace/WhatChangedCard.tsx), [web/src/components/workspace/HistoricalReplayDrawer.tsx](web/src/components/workspace/HistoricalReplayDrawer.tsx), updates to `ClinicalWorkspace.tsx`, `PharmacyReviewPanel.tsx`, `BillingAccessPanel.tsx`, `page.tsx`, `types.ts`, `api.ts`, `format.ts`, [web/tests/e2e/phase2.spec.ts](web/tests/e2e/phase2.spec.ts), and `web/playwright.config.ts` (`workers: 1` for sequential disposable-DB E2E runs; screenshots routed to `docs/phase-2/`).

## Reproduction Commands & Actual Results

All checks ran locally on disposable PostgreSQL (`postgres:16-alpine`) and fixture Meko state with zero external API calls:

```sh
shasum -a 256 -c design-v1.0.sha256
cargo fmt --all -- --check
cargo clippy --workspace --offline --all-targets -- -D warnings
.agent/skills/impeccable/scripts/impeccable detect --json web/src/app/page.tsx web/src/components/workspace/ web/src/app/globals.css
python3 -B scripts/run-integration.py
./scripts/test-local.sh --browser
```

| Check | Result |
|---|---|
| `shasum -a 256 -c design-v1.0.sha256` | **Passed** (`OK` for both frozen files before and after) |
| `cargo fmt --all -- --check` | **Passed** |
| `cargo clippy --workspace --offline --all-targets -- -D warnings` | **Passed** (0 warnings) |
| `cargo test --offline --workspace -- --test-threads=1` | **Passed** — **18 passed, 0 failed, 0 ignored** (1 API HTTP/SSE, 11 Phase 1 gateway/DB, 3 Phase 2 gateway/DB/race/replay, 3 Meko parser/loopback) |
| Frontend (`tsc --noEmit`, `next lint`, `next build`, static marker scan) | **Passed** (0 errors, 0 ESLint warnings, 0 private markers in `.next/static`) |
| Impeccable static detector | **Passed** (`[]` — 0 findings) |
| Playwright Chromium E2E (`phase1.spec.ts` + `phase2.spec.ts`) | **Passed** — **2 passed, 0 failed** (`12.1s` total; 0 horizontal overflow across 1440, 1280, 1024, 768, 390, 360px) |
| Offline integration plan (`python3 -B scripts/run-integration.py`) | **Passed** (offline plan only; 0 live calls) |

## Visual Verification & Screenshots

All Phase 2 renders are stored in `docs/phase-2/` (leaving `docs/ui-redesign/` and `docs/repair-screenshots/` untouched):

- **Update Pending & What Changed? (1440×900):** [Clinical Update Pending + What Changed](docs/phase-2/p2-01-update-pending-what-changed-1440.png) · [Pharmacy Update Pending (Blocked Until Verified)](docs/phase-2/p2-02-pharmacy-update-pending-1440.png)
- **Post-Withdrawal & Revised Handoff (1440×900):** [Pharmacy Earlier Report Withdrawn](docs/phase-2/p2-03-pharmacy-withdrawn-1440.png) · [Clinical What Changed Complete + Revised Handoff](docs/phase-2/p2-04-what-changed-complete-1440.png)
- **Authorized Historical Replay (1440×900):** [Historical Replay Drawer (No Live AI Rerun)](docs/phase-2/p2-05-historical-replay-drawer-1440.png)
- **Unaffected Control (1440×900):** [Billing Claim CLM-101-8842 Unchanged](docs/phase-2/p2-06-billing-unchanged-1440.png)
- **Responsive Breakpoints:** [Tablet 1024×768](docs/phase-2/p2-07-what-changed-1024.png) · [Mobile 390×844](docs/phase-2/p2-08-what-changed-390.png)

Visual critique fixes applied after inspecting initial renders: added `flex-wrap` to the mobile verified-handoff badge so SHA-256 digests wrap cleanly at `390px`, refined the post-handoff Clinical CTA to `"View Pharmacy result"` once Pharmacy has already re-checked, and paired Pharmacy's `"Update pending"` heading with a complementary `"Blocked until verified"` badge.

## Short Demo Walkthrough (Local Fixture Mode)

1. Run `./scripts/dev-up.sh` and open [http://localhost:3000](http://localhost:3000).
2. In **Clinical**, click **Compare notes → Review what to share → Approve and share**. Wait for **Shared with Pharmacy** (the local publisher verifies delivery).
3. Switch to **Pharmacy**, click **Check shared history** → **Review required**. Switch to **Billing** to note `Claim CLM-101-8842` (`Current · Unchanged`).
4. Return to **Clinical**, click **Save clinical handoff**, then click **Load signed addendum** → **Review correction** → **Approve withdrawal**.
5. Observe **Update pending** and the **What changed?** summary immediately marking the original report `Withdrawn`, Pharmacy alert `Outdated`, Clinical handoff `Outdated`, and Billing `Unchanged` with the safety notice that withdrawal does not establish medication safety.
6. Switch to **Pharmacy**, click **Check shared history** → **Earlier report withdrawn · History unresolved**. Return to **Clinical** and click **Prepare revised handoff**.
7. Click **Inspect historical** on any outdated row in **What changed?** to open the **Historical Replay** drawer (verified stored hashes, rule version, approver, outdated reason, replacement ID, zero AI rerun).

## Connected Calls, Remaining Limitations & Phase 3 Handoff

- **Connected calls & quota:** `0` Meko Cloud calls, `0` Gemini calls, `0` credits used in Phase 2. Connected Gemini/Meko verification and native Observe trace correlation remain pending separate authorization (unchanged from `PHASE-1-REPAIR-STATUS.md`).
- **Remaining limitations:** Single-account solo deployment (`G17`/`G18` unavailable); `P-102` similar-name control, full Access Comparison view, and full Decision Timeline remain deferred to Phase 3.
- **Next step:** Begin Phase 3 using [PHASE-3-PROMPT.md](PHASE-3-PROMPT.md) — add synthetic patient `P-102` as a similar-name control, implement the Access Comparison and Decision Timeline screens with real server-side authorization, and verify governance cases `G03`–`G16`.
