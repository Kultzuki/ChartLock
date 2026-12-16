# ChartLock Phase 1 · Implementation Status & Handoff

> **Historical report, superseded for operations on 16 December 2026.** Use [the repair status](PHASE-1-REPAIR-STATUS.md) for current commands and evidence. Sections 1–5 record the original implementation team's claims. The original tests could reset the configured database, the API reseeded on startup, and prior coverage did not establish immutable approvals, restart safety, scoped streams or successful live reader verification. The original provider script used a hardcoded payload. Its results are separate from any human-approved application publication.

**Mode default:** `fixture` (zero external API consumption)  
**Deployment model:** Solo participant · Application-only gateway isolation fallback (1 Meko account, 1 server-only API key inside trusted Rust processes)  
**Frozen baseline checksums:** Verified intact via `shasum -a 256 -c design-v1.0.sha256`

---

## 1. Implemented Features
- **Synthetic Patient P-101 (Priya Sharma):** Two dated conflicting clinical notes (`2026-04-12` Primary Care "No known drug allergies" vs `2026-10-02` Emergency Intake "reported diffuse maculopapular rash after oral penicillin" containing unique private marker `PRIVATE-SYNTH-P101-MARKER-7429`), proposed order (`Amoxicillin/clavulanate 875/125 mg PO q12h`), reviewed DailyMed/CDC rule card (`RULE-BETA-LACTAM-V1`), and synthetic billing claim (`CLM-101-8842`). Held-out expected answers live strictly in `fixtures/expected/p101-answers.json` outside search documents and model prompts.
- **Rust Backend (`crates/`):**
  - `chartlock-core`: Strict domain types, explicit persistent `FactLifecycleState` / `OutboxState` state machines, independent deterministic Rust evidence validator (patient, subject, verbatim quote offsets, uncertainty preservation, zero private marker leakage), and deterministic beta-lactam medication rule engine (`HistoryUnresolved` vs `ReviewRequired` vs `SourceUnavailable`).
  - `chartlock-db`: SQLx PostgreSQL repository with embedded migrations (`migrations/0001_initial_schema.sql`), non-owner roles (`chartlock_app`, `chartlock_publisher`, `NOBYPASSRLS`), `FORCE ROW LEVEL SECURITY` policies, transaction-local `SET LOCAL` patient/role context, atomic approval+outbox commit transaction (blocks stale source revisions `L06`, duplicate submits `L03`, and revoked assignments `G15`), and restart-safe outbox recovery.
  - `chartlock-llm`: `LlmClient` trait with `FixtureLlmClient` and `GeminiClient` (`gemini-3.8-flash`, `x-goog-api-key` header, `responseMimeType: "application/json"`, strict `responseSchema`, token & latency tracking).
  - `chartlock-meko`: `MekoAdapter` trait with `FixtureMekoAdapter` (cross-process file-backed + fault injection for `L04`, `L05`, `E09`) and `LiveMekoAdapter` (`rmcp 3.15.0` MCP tool params + `reqwest` REST/Streamable HTTP with `User-Agent: chartlock/0.1` and local call budget guard).
  - `chartlock-gateway`: Strictly role-scoped gateways (`ClinicalGateway`, `PharmacyGateway`, `BillingGateway`, `PublisherGateway`) enforcing server-authenticated sessions, active assignments, fixed datapack bindings, and fail-closed audit logging.
  - `chartlock-api` & `chartlock-publisher`: Two separate processes — Axum HTTP/SSE API (`:8080`) with HttpOnly signed session cookies and progress-only SSE stream, plus separate crash-safe publisher worker.
- **Next.js Clinical Care Workspace (`web/`):**
  - Designed with the installed Impeccable skill (`PRODUCT.md` via `init`, `DESIGN.md` via `document`, visual critique & polish across `1440px`, `1024px`, and `390px`).
  - Opens directly into P-101 Priya Sharma with dated record timeline, verbatim evidence reader, side-by-side conflicting sentence comparison, exact outgoing disclosure preview, approve/reject controls, SSE publication status, fresh pharmacy reconciliation (`History unresolved` → `Review required`), billing allow/deny workspace, and role-scoped audit history.

---

## 2. Directory Structure
```text
ChartLock/
├── Cargo.toml                  # 7-crate Rust workspace
├── docker-compose.yml          # Local PostgreSQL 16 (127.0.0.1:5433)
├── migrations/
│   └── 0001_initial_schema.sql # Schema, non-owner roles, FORCE RLS
├── fixtures/
│   ├── p101/                   # Synthetic notes, order, claim, reference, manifest.json
│   └── expected/               # Held-out p101-answers.json (never indexed)
├── crates/
│   ├── chartlock-core/         # Domain types, state machine, validator, rules
│   ├── chartlock-db/           # SQLx repo, RLS scoped tx, seed/reset
│   ├── chartlock-llm/          # Fixture + Gemini 3.8 Flash client
│   ├── chartlock-meko/         # Fixture + Live Meko (rmcp + REST) adapter
│   ├── chartlock-gateway/      # Role-scoped gateways + Phase 1 acceptance tests
│   ├── chartlock-api/          # Axum HTTP + SSE server binary
│   └── chartlock-publisher/    # Separate outbox publisher worker binary
├── web/                        # Next.js 15 App Router + TypeScript + Tailwind + Playwright E2E
├── scripts/
│   ├── dev-up.sh               # Reproducible local startup (Postgres + API + Publisher + Web)
│   ├── reset-fixture.sh        # Local fixture-only reset
│   └── run-integration.py      # Controlled Free-tier Gemini + Meko Cloud verifier
├── docs/screenshots/           # 7 synthetic-only screenshots (1440px, 1024px, 390px)
├── PRODUCT.md                  # Impeccable init product truth
├── DESIGN.md                   # Impeccable document visual system
└── PHASE-1-STATUS.md           # This handoff report
```

---

## 3. Environment Variables (No Secrets Shown)
- `.env` (user-managed, untouched, gitignored): `MEKO_API_KEY`, `GEMINI_API_KEY`, `CHARTLOCK_MODE=fixture`, `LLM_PROVIDER=gemini`, `LLM_MODEL=gemini-3.8-flash`, `MEKO_MCP_URL`, `MEKO_API_URL`.
- `.env.local` (auto-generated, `chmod 600`, gitignored): `MIGRATION_DATABASE_URL`, `DATABASE_URL` (`chartlock_app`), `PUBLISHER_DATABASE_URL` (`chartlock_publisher`), `SESSION_SECRET`, `API_BIND_ADDR`, `WEB_ORIGIN`, `MEKO_CALL_BUDGET`, and resolved `P101_*_DATAPACK_ID` UUIDs.
- Frontend (`web/`) receives ONLY `NEXT_PUBLIC_API_BASE_URL=http://localhost:8080` — zero secrets in browser bundles or Docker images.

---

## 4. Original command list retired

The earlier startup, reset, test and provider commands have been replaced. Use the [isolated repair harness](PHASE-1-REPAIR-STATUS.md). The original setup targeted the developer database.

## 5. Automated Test & Verification Results
- **Rust (`cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --workspace`):** **PASS** (0 warnings, 0 failures).
  - Verified Phase 1 cases in `fixture` mode: `C04`, `G14`, `L01`, `L02`, `G08`, `C05`, `G01`, `G02`.
  - Verified robustness & governance cases: `L03` (duplicate approval blocked), `L04` (timeout after `memory_add` reconciled on retry), `L05` (skipped promote reconciled via paginated listing beyond page 1), `L06` (stale source SHA-256 blocked), `L09` (fabricated citation rejected), `C02` (family attribution rejected), `G05` (billing audit scoping), `G07` (pharmacy raw source denied), `G15` (revoked assignment at commit blocked), `E09` (source unavailable distinct from history unresolved), PostgreSQL `FORCE RLS` cross-role isolation, restart recovery, and `artifact_put`/`artifact_get` SHA-256 read-back.
- **Frontend (`tsc --noEmit`, `next lint`, `next build`, `npx playwright test`):** **PASS** (0 errors/warnings; E2E passed in ~3.4s exercising rejection run, approval + separate publisher + fresh pharmacy review run, billing allow/deny + zero `PRIVATE-SYNTH-P101-MARKER-7429` leakage, and zero horizontal overflow at `1440px`, `1024px`, and `390px`).
- **Impeccable Visual Critique & Polish:**
  - Inspected screenshots at `1440px`, `1024px`, and `390px` (`docs/screenshots/01-*.png` through `07-*.png`).
  - Fixed two layout issues found during visual critique: (1) moved `Synthetic data` badge into the session sub-bar so the 1440px header aligns on one crisp row; (2) changed discrepancy comparison cards to `xl:grid-cols-2` and tuned `lg:` rail widths so 1024px laptop viewports never squeeze comparison headers.

---

## 6. Real Free-Tier Provider Integration Results & Quota Usage
- **Historical standalone Meko probe, partial.** The original report counted 12 requests and 5/10 packs. Those requests do not map to one shared 1,000-call quota. Current inventory and individual meters remain unknown. Preserve the default pack, existing four P-101 packs and reserve.
  - Provisioned & persisted in `.env.local`:
    - `p101-clinical`: `53e3f29d-ffa6-4df9-8190-9205faf1bb11`
    - `p101-pharmacy`: `0b08722d-8b5f-487f-90e4-1a879d7c04b3`
    - `p101-shared-care`: `7a779ea2-7ee7-4a88-8dcc-f675462d4678`
    - `p101-billing`: `b2e48eae-3499-4cd2-8db6-b61fcf3d5e4a`
  - The probe reported `conversation_search_opt_out: true`. Its parser could default to success when evidence was missing. Independent verification is pending.
  - The probe reported a before-sharing list count of zero. That historical observation cannot establish a clean app G14 baseline.
  - Reported standalone `memory_add` (metadata passed as JSON string per Meko MCP schema) + `memory_promote` (`inserted_ids: ["f0ae241c-8361-40b9-b10c-baab86137447"]`, `add_to_promote_ms: 3618 ms`, `publisher_conversation_id: 0b6227a2fd9156ff75146280f76e9762`).
  - Reported standalone `artifact_put` + `artifact_get` SHA-256 read-back in `p101-clinical` (`cb736d243935cfcb5538bf6d5d1871f963259361c55c14cb48d5b07daaf0ef61`, `clinical_handoff_conversation_id: 273f94384f8555f7be5ebca589f6599a`).
  - **AMP Postgres:** `datapack_ysql_connection_string` on `meko_default_datapack` is empty (`""`); local Docker PostgreSQL 16 with `FORCE RLS` is active as the approved fallback.
- **Google AI Studio (`gemini-3.8-flash`):** **PENDING (one reported read timeout at 35s, cause unknown)** during the integration check. The model `models/gemini-3.8-flash` was confirmed listed on the configured key; no billing was enabled and no silent provider/model fallback occurred.
- **Provider-only isolation (`G17`, `G18`):** **UNAVAILABLE under single-account solo deployment.** Equivalent application-level gateway denials are implemented and verified separately.
- **Deferred** — Corrections and replay belong to Phase 2. P-102 and the full comparison and timeline screens belong to Phase 3.
