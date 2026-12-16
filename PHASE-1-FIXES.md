# ChartLock · Pre-Phase 2 repair prompt

Implement and verify the repairs below in this workspace. Stop before Phase 2. Read AGENTS.md, PHASES.md, PHASE-1-PROMPT.md and PHASE-1-STATUS.md. Read PHASE-2-PROMPT.md for context only. Preserve the frozen design, cases and checksums. This is a repair pass within Phase 1. Use one Meko account, existing packs, Rust, local PostgreSQL, Gemini and the existing UI. Keep secrets private, use synthetic data, and follow the project's Impeccable instructions for UI changes.

Start offline. **Before running any existing reset, DB-backed test, browser suite or startup script, isolate test data and check the target.** Do not run the current scripts/run-integration.py. Do not provision, delete, promote, spend credits or change cloud settings as part of this repair. Preserve the developer's existing state. Keep the normal demo usable.

## Local requirements before Phase 2

### 1. Protect developer data and separate modes

- Inspect crates/chartlock-gateway/tests/phase1_acceptance.rs, crates/chartlock-db/src/seed.rs, scripts/reset-fixture.sh, the API reset handler, Playwright and database configuration. The acceptance setup currently uses configured DB URLs. Both reset paths delete all decision dependencies.
- Give tests a disposable database and isolated fixture store, with separate targets per concurrent test or serialized setup. Refuse unsafe targets before migration, seeding, file deletion or reset. Restrict demo reset to an explicit local fixture action. Scope dependency deletion through the affected decisions and preserve unrelated records. Keep test, demo and connected storage separate. Guard worker claim and recovery against mode mismatches, including after restart.
- **Prove** a reset preserves another synthetic run's audit, decisions and dependency links. A worker configured for connected mode must never send a fixture job to a provider. Use a recording fake for this test.

### 2. Keep revocations effective and sessions scoped

- crates/chartlock-api/src/main.rs calls seed_p101_fixture on startup. crates/chartlock-db/src/seed.rs clears revoked_at, renews assignments, and rewrites source content under an existing version. Make normal startup non-destructive. Use explicit bootstrap for initial records. A changed document requires a new revision.
- Keep username-only login and auto-selection of clinician in web/src/app/page.tsx confined to the local fixture demo. Require trusted server-side authentication for connected sessions or disable connected login until configured. Check active assignment and role for audit reads. Authorize before emitting progress. Filter each stream by authorized patient, role and run, ending delivery after logout or revocation.
- **Prove** revoke → restart → still denied, including audit and progress. Test the actual clinical API as billing and pharmacy, alongside allowed billing work. Measure zero unauthorized retrievals with a recording adapter. Replace hardcoded verification booleans with evidence or accurate policy wording.

### 3. Preserve the exact reviewed version

- Inspect run_clinical_extraction in crates/chartlock-gateway/src/lib.rs, the fact upsert and commit_disclosure_decision in crates/chartlock-db/src/repo.rs, and the review API/UI. Re-extraction currently uses the same v1 identifiers. The conflict update can replace approved bytes while preserving the old status.
- Reuse an identical draft safely. Preserve decided revisions forever. A changed proposal needs a distinct revision and fresh review. Prevent a new draft from becoming the current published fact. Bind the displayed review to the exact canonical outgoing bytes, patient, version, both source revisions and hashes, audience, destination and policy. Recompute and check these inside the approval transaction along with assignment. Reject stale previews without creating an outbox job. Refresh the preview and require another human decision.
- In crates/chartlock-core/src/validator.rs reject empty, whitespace-only and irrelevant citations. Validate document ownership and that quoted evidence supports the proposed subject, substance, manifestation and uncertainty. Reject unsupported fields or require review without publishing. Keep answers out of inference.
- **Prove** published and rejected v1 survive repeated extraction and restart byte-for-byte. Changing only the proposal while keeping the source unchanged must invalidate an old approval. Include empty quotes, a real but unrelated sentence and a family attribution mislabeled by the model.

### 4. Make publication and fresh pharmacy verification reliable

- In crates/chartlock-gateway/src/lib.rs distinguish a failed lookup from confirmed absence. A failed reconciliation must never cause a second add. A missing or failed exact read-back must prevent promotion. Match the intended pack, publication, approved digest, version and remote ID or a documented provider ID mapping. Identical text alone is insufficient. Preserve uncertain jobs for bounded retry and reconcile them safely after restart. Never reclaim another active worker's job.
- In crates/chartlock-meko/src/live.rs test the actual response shapes against sanitized examples. The report mentions inserted_ids while the Rust adapter reads inserted. Handle returned ID arrays, skips and unknown shapes explicitly. Never assume a search hit is promoted if the field is missing. Require independent collective membership and an active approved digest. If filtering removes every search hit, check the paginated collective list. Keep provider failure distinct from a successful search with no eligible evidence.
- **Prove** timeout after add, missing pre-promotion read, same text with wrong ID, successful HTTP with skipped ID, unknown promotion flag, stale first page with a valid later item, and restart during publication. Assert exact call counts and resulting database and visible UI state. Do not mark a job verified on uncertainty.

## Connected checks to prepare separately

Make scripts/run-integration.py safe by default. Separate Gemini-only diagnostics from Meko reads. Ensure neither can provision packs, rewrite configuration or publish a hardcoded approval. Missing opt-out evidence is unknown. Never replay the previous probe to get a clean before-state. Preserve its existing cloud record and distinguish it from an app-approved publication.

Document one bounded, separately authorized connected check using the existing P-101 packs. Require actual indexed clinical evidence, schema-valid Gemini extraction through Rust, exact human approval, worker publication, fresh pharmacy retrieval matched to the verified record, and a correlated native Meko trace where available. Record sanitized results by step. Keep missing proofs pending. Track the separate quota meters. The prior 35-second Gemini timeout does not establish a provider outage. G17 and G18 remain unavailable with one account.

## Finish

Run the checksum check, Rust format, lint, tests, frontend typecheck, lint, production build and browser regressions against isolated targets. Preserve the Phase 1 cases and add the tests above. Record commands, failures and fixes, and distinguish fixture, provider probe and connected app results in PHASE-1-REPAIR-STATUS.md. Correct any overstated claims in PHASE-1-STATUS.md while preserving historical results. State whether local Phase 2 can start and which live checks remain pending.

Leave correction, dependency propagation, historical replay and the version-matched handoff to Phase 2. The current handoff picks a latest fact and a review flag independently, so Phase 2 must join the exact decision and fact version before rendering. Leave P-102 and the full comparison screens for Phase 3.
