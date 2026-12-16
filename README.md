# ChartLock

**A hospital team needs to share one piece of a patient's story. What happens if that piece turns out to be wrong?**

ChartLock is a working web application for ContextCon Challenge 06. It helps a doctor and a pharmacist compare records, share a reviewed finding, and correct the work that depended on it—while Billing staff can still do their jobs without opening the medical file.

**Project stage (Phases 1–4 complete locally)** — The Rust gateway, publisher worker, PostgreSQL RLS schema, Next.js workspace (Care Workspace, Access Comparison, Decision Timeline, and Evidence Quality checks), offline synthetic FHIR R4 dataset pipeline, and full local regression suite are built and verified in offline synthetic fixture mode (`CHARTLOCK_MODE=fixture`). All data is fictional and for human review only. Connected provider verification and held-out Phase 5 evaluation remain pending.

## Follow Priya through one visit

Priya is a fictional patient. A doctor is reviewing a proposed medicine. An older visit says “No known allergies.” A more recent emergency note says “Rash after penicillin.” The same note mentions an unrelated personal issue. The pharmacist needs enough information to review the order. Sending the full note would also reveal that private detail.

### 1. What does pharmacy know right now?

The pharmacist opens Priya's record. There is a proposed order and no reviewed reaction history available yet. ChartLock says **“History unresolved.”** An empty search cannot tell us that a patient has no allergies.

### 2. What did the clinical assistant find?

The clinical assistant reads the notes it has permission to open. It highlights the two sentences side by side, with dates and links to the originals. The doctor can see the disagreement without searching the whole file.

### 3. What exactly will leave the doctor's workspace?

The doctor sees a preview.

> **Who can read this?** The assigned clinical and pharmacy teams.  
> **What will they see?** A rash after penicillin was reported. The report is unconfirmed.  
> **What stays private?** The complete emergency note and the unrelated details.

The doctor can reject the proposed message. Nothing goes into shared care in that case. Approval gives permission to share that wording. The report can still be medically uncertain.

### 4. How does the pharmacist learn it?

A small background program saves only the approved information in the patient's shared Meko folder. It checks that a fresh pharmacy session can find the right version. The original doctor chat can be closed. The pharmacist can still find the report because the system saved it for authorized readers.

The pharmacy assistant compares that report with the proposed order using a reviewed rule. It asks a person to review a possible conflict and shows the evidence it used. The clinical assistant can include the result in a **handoff**, a short summary for the next person taking care of Priya.

### 5. Can billing see the same thing?

Billing can check whether a claim is pending. If someone in billing asks for the emergency note, ChartLock declines before fetching it and records the denied request. The restriction also applies to downloads, previous conversations and the history screen.

### 6. Someone corrects the note. What changes?

A signed fictional correction says the reaction was the mother's. The clinician reviews it and withdraws the earlier statement about Priya. Pharmacy only needs to learn that the earlier report was entered in error.

| Item | What ChartLock should do |
|---|---|
| Original report | Keep it in the authorized history. Stop using it for new decisions immediately. |
| Pharmacy alert based on that report | Mark it outdated and repeat the check with the corrected information. |
| Summary that quoted the alert | Mark it for revision, even though it never quoted the original note directly. |
| Claim status and a second patient's chart | Leave them alone. Neither relied on the corrected report. |

While the new version is being saved, the app shows **“Update pending.”** If a draft was being written from the old version, it gets checked again before anyone sees it. Removing an earlier reason for concern does not establish that a medicine is safe.

### 7. Can someone explain what happened later?

An authorized reviewer opens **What changed?** They can follow the original note to the approved message, the rule, the alert, the handoff and the correction. They can see what was known at the time and what people should use today. Opening historical evidence is itself subject to permission checks.

## What users see on screen

| Screen | Question it answers |
|---|---|
| Care workspace | What matters for this visit, and what am I being asked to review? |
| Access comparison | Can each team do its job while private material stays out of its view? Only an authorized demonstrator can compare sessions. |
| Decision timeline | Why did this alert appear, who approved the information, and what changed later? |

## What each part does behind the scenes

An **agent** is an AI assistant with a specific job and a limited set of actions. Three assistants can use the same AI model while receiving different information. The people using the app remain responsible for review.

| Part | Job |
|---|---|
| Clinical assistant | Finds disagreements in visit notes, prepares a summary and suggests a small fact to share. |
| Pharmacy assistant | Compares orders with reviewed reports, medication history and relevant lab results. Points out missing information. |
| Billing assistant | Checks a claim or identifies missing administrative details. |
| Next.js website | Shows the three screens and progress updates. It displays a draft only after checks finish. |
| Rust backend | Checks the signed-in person, patient's assignment and purpose of each request. Runs the rules and coordinates each step, including waiting for a human. |
| Publisher | A separate program that sends an approved message, checks delivery and handles interrupted saves without blindly creating duplicates. |
| Meko | Keeps searchable documents, permitted conversations, shared facts, saved reports and records of its operations. |
| PostgreSQL | Keeps exact lab values, dates, permissions, versions and links between evidence and the work that used it. AMP is the preferred place to run this database if available. |
| Python, Synthea and Adaption | Prepare imaginary patients, varied writing styles and test cases before the demonstration. Expected answers are kept separately. |

### Meko words in everyday language

- A **datapack** is a folder with an access list. Each patient gets clinical, pharmacy, billing and shared-care folders.
- A **knowledge base** is the searchable collection of source documents, such as visit notes and reviewed reference material.
- A **conversation** is a saved exchange inside the relevant team's folder. It can contain sensitive information.
- **Memory** stores a short fact for later. **Promotion** makes that fact available to members of the same folder. ChartLock creates an approved copy in shared care so the full clinical note stays in clinical.
- An **artifact** is a saved output such as a handoff. A **trace** records steps that led to an output. ChartLock adds its own records for approvals, database checks and denials that happen before Meko is contacted.
- **Learning** here means a later session can use newly approved information. We can repeat a previously unsuccessful search and see whether it improved. The underlying AI model does not need to be retrained.

## What is implemented through Phase 4

- **Phase 1 — End-to-end bounded sharing & role isolation:** Three task-specific gateways (`Clinical`, `Pharmacy`, `Billing`), PostgreSQL 16 with transaction-local Row-Level Security (RLS), human-approved disclosure of exact SHA-256 bytes, separate outbox publisher worker with idempotent reconciliation, and Billing denial before retrieval (`0` clinical reads, `0` Meko calls).
- **Phase 2 — Signed corrections, invalidation & historical replay:** Signed attribution addendum withdrawal, immediate blocking of superseded shared facts, atomic invalidation of direct (Pharmacy alert) and indirect (Clinical handoff) dependents, deterministic in-flight draft cancellation, *What changed?* summary, authorized historical replay drawer, and unaffected Billing control.
- **Phase 3 — Multi-patient isolation, Access Comparison, Decision Timeline & Governance (`G01`–`G16`):** Second similar-name synthetic patient (`P-102`, `Priya V. Sharma`, maternal family history only) with independent 4-pack mappings, role-safe `PatientIdentity` (zero clinical/scenario labels in directory or unauthorized responses), privileged read-only local Access Comparison with distinct ephemeral server sessions and guaranteed cleanup, role-scoped Decision Timeline with chronological snapshots, and Nebius Token Factory (`deepseek-ai/DeepSeek-V4.1-Flash-1017`) shared configuration resolver + separate quota accounting.
- **Phase 4 — Offline synthetic FHIR R4 dataset & generalized evidence quality (`C01`–`C12`, `E01`–`E10`):** Deterministic offline Python FHIR R4 pipeline (`dataset/`) producing leak-free `dev` (22 cases) and sealed `held_out` (22 cases for Phase 5) splits with isolated scoring labels and optional Adaption Labs dry-run/quarantine integration (`0` credits spent); generalized document-first Rust validator and deterministic clinical/pharmacy/lab rules with pinned primary references (DailyMed, CDC, FDA vs `DEMO-EGFR-FRESHNESS-180D`); Nebius offline loopback contract tests; and role-scoped Evidence Quality & Reference Checks in the UI.

### Honest boundaries
- **Solo-account enforcement:** All local isolation is enforced by the trusted Rust gateway, server sessions, and PostgreSQL RLS. Provider-level multi-account isolation (`G17`, `G18`) is unavailable under one Meko account.
- **Offline fixture mode:** All 44 Rust tests, 4 Python pipeline tests, and 5 Playwright E2E specs run locally against synthetic fixtures with zero external API calls, credits, or cloud changes. Connected provider verification and held-out Phase 5 benchmarking are not yet run.

## Run and test locally

Requirements: Docker Desktop (PostgreSQL 16), Rust (`cargo`), Node.js (`npm`), and Python 3.

### Start the interactive demo
```bash
./scripts/dev-up.sh
```
Starts local PostgreSQL 16, seeds `P-101` and `P-102`, launches `chartlock-api` (`http://127.0.0.1:8080`), `chartlock-publisher`, and the Next.js workspace at **`http://localhost:3000`**.

Reset a synthetic patient anytime with `./scripts/reset-fixture.sh P-101` or `./scripts/reset-fixture.sh P-102`.

### Run all automated tests
```bash
# 44 Rust tests + Next.js typecheck/lint/build + private-marker scan + 5 Playwright E2E specs
./scripts/test-local.sh --browser

# Offline synthetic FHIR R4 dataset pipeline + Python unit tests
python3 -B dataset/pipeline.py
python3 -B -m unittest discover -s dataset/tests -v

# Formatting and strict Clippy lints
cargo fmt --all -- --check
cargo clippy --workspace --offline --all-targets -- -D warnings
```

**For contributors** — [Implementation handoff](AGENTS.md) · [Visual design system](DESIGN.md) · [Evaluation cases](evaluation-cases.jsonl)
