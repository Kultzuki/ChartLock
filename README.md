<p align="center">
  <img src="docs/assets/hero-banner.svg" alt="ChartLock — Patient Context, Governed (Powered by Meko)" width="100%" />
</p>

# ChartLock

**A hospital team needs to share one piece of a patient's story. What happens if that piece turns out to be wrong?**

ChartLock is a working web application for ContextCon Challenge 06. It helps a doctor and a pharmacist compare records, share a reviewed finding, and correct the work that depended on it—while Billing staff can still do their jobs without opening the medical file.

**Project stage (Phases 1–6 complete locally · synthetic fixture mode)** — The Rust gateway, independent outbox publisher worker, PostgreSQL 16 RLS schema, Next.js workspace (Care Workspace, Access Comparison, Decision Timeline, and Evidence Quality checks), offline synthetic FHIR R4 dataset pipeline, strict evaluation harness (`chartlock-eval` + `eval/score_phase5.py`), and submission rehearsal package are built and verified locally (`CHARTLOCK_MODE=fixture`, `0` external API calls or credits spent). All data is synthetic and for human review only — no clinical validation, prescribing, or clearance claims. The [connected application](#2-connected-application) uses separate role sessions and real Meko and Nebius adapters. The benchmark CLI still stops at preflight in connected mode.

## Ask ChartLock

Under the patient’s name, choose **Summarize visits**, **Summarize medication** or **Summarize claim**. Expand any source label to inspect the evidence. Try a suggested question or ask “Tell me more” after an answer. The assistant uses the selected role’s records and keeps drafts private. A clinical handoff draft never triggers approval or sharing.

[How the assistant uses AI, handles corrections and limits access](docs/assistant-v1.1.md)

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

<table>
  <tr>
    <td align="center" width="33%">
      <img src="docs/assets/screen-care-workspace.png" alt="ChartLock Care Workspace — Bounded Disclosure Preview" /><br/>
      <sub><b>1. Care Workspace</b> · Conflicting notes &amp; exact privacy preview</sub>
    </td>
    <td align="center" width="33%">
      <img src="docs/assets/screen-access-comparison.png" alt="ChartLock Access Comparison — Role Isolation" /><br/>
      <sub><b>2. Access Comparison</b> · Allowed work vs. blocked requests (0 reads)</sub>
    </td>
    <td align="center" width="33%">
      <img src="docs/assets/screen-decision-timeline.png" alt="ChartLock Decision Timeline — Full Audit Trail" /><br/>
      <sub><b>3. Decision Timeline</b> · Step-by-step audit &amp; historical replay</sub>
    </td>
  </tr>
</table>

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

## Architecture & data boundaries

<p align="center">
  <img src="docs/assets/architecture-flow.svg" alt="ChartLock Governed Context &amp; Correction Flow" width="100%" />
</p>

```mermaid
flowchart LR
  UI["Next.js Web UI\n(3 screens: Care, Access Comparison, Timeline)"] -->|Authenticated session cookie| API["Trusted Rust API & Scoped Gateways\n(Clinical · Pharmacy · Billing)"]
  API -->|Transaction-local RLS| PG[("PostgreSQL 16\n(Notes, Orders, Claims, Approvals,\nOutbox, Dependencies, Audit)")]
  API -->|Outbox entry only after\nhuman SHA-256 approval| PUB["Separate Publisher Worker\n(chartlock-publisher)"]
  PUB -->|Single server-only Meko key| MEKO["Meko Context Layer\n(Fixture local / Cloud connected)\n4 packs/patient + private default"]
  API -->|Scoped read-only\ncollective check| MEKO
  API -.->|Optional connected mode\nNEBIUS_API_KEY placeholder| LLM["LLM Adapter\n(Default: FixtureLlmClient;\nOptional: Nebius DeepSeek-V4.1-Flash-1017)"]
```

### Role & access matrix (application-enforced under single-account Meko)

| Role / Component | Permitted reads | Permitted writes | Denied before retrieval (`0` clinical reads, `0` Meko calls) |
|---|---|---|---|
| **Clinical** (`clinician_1`, assigned) | Patient clinical notes, discrepancies, proposed orders, approved shared facts, clinical handoffs, own timeline & historical replay | Clinical extractions, human disclosure approvals/rejections, signed addendum withdrawals, clinical handoffs | Billing claim details; other unassigned patients (`G04`/`G09`) |
| **Pharmacy** (`pharmacist_1`, assigned) | Proposed medication orders, verified approved shared-care facts (exact `fact_id`, `version`, canonical SHA-256 digest), reviewed rules | Pharmacy order evaluations (fresh sessions) | Raw clinical notes (`G07`), private narratives, shared-care writes, Billing claims, clinical progress streams |
| **Billing** (`billing_1`, assigned) | Administrative claim status (`CLM-101-8842`) only | Billing claim status check | Clinical notes (`G02`), shared-care memory (`G03`), clinical progress streams `/api/events/stream` (`G06`), delegated clinical reads (`G16`) |
| **Publisher Worker** (`chartlock-publisher`) | Approved `publication_outbox` rows only | Idempotent Meko `memory_add` → `memory_promote` → collective read-back verification (`published_verified`) | Never alters clinical notes or approves disclosures |
| **Privileged Demo Comparison** | Read-only local comparison using 3 distinct ephemeral server sessions with guaranteed cleanup | None | Never leaks private markers into Pharmacy/Billing payloads |

### Signed correction & invalidation flow

1. A signed synthetic addendum (`doc-p101-addendum-01`) clarifies that the reported penicillin reaction belonged to the patient's mother.
2. The clinician previews and approves the exact minimal withdrawal (`F-101-01 v2`, `reaction_withdrawn`) — family history details stay clinical-only.
3. Approval immediately blocks `v1` for new decisions and atomically marks direct (Pharmacy alert) and indirect (Clinical handoff) dependents `outdated` (`2/2` dependents invalidated in PostgreSQL).
4. The separate publisher verifies `v2` in shared care while `v1` remains in the pack; a fresh Pharmacy session retrieves `v2` (`0` stale-version uses) and transitions to *Earlier report withdrawn · History unresolved* (never asserting universal drug safety).
5. Authorized reviewers open **What changed?** or **Historical replay** to inspect the original decision, inputs, outcome, and SHA-256 source/artifact hashes marked historical — with zero live inference and zero effect on Billing (`CLM-101-8842`) or similar-name control `P-102` (`Priya V. Sharma`).

## Verified evidence & honest boundaries

<p align="center">
  <img src="docs/assets/metrics-chart.svg" alt="ChartLock Verified Offline Evaluation Metrics" width="100%" />
</p>

All evidence is labeled strictly by execution mode:

| Evidence mode | What is verified | Exact report / artifact path |
|---|---|---|
| **Offline fixture & local PostgreSQL** (`CHARTLOCK_MODE=fixture`, `llm_calls=0`) | **48/48** applicable frozen acceptance cases pass (`G17`, `G18` unavailable under one Meko account); **0/17** unauthorized exposures (`G12` omitted as policy-escalation check); **0/2** active stale-version uses (`L07`/`L08`; `L10` omitted as historical replay); **2/2** recursive dependent invalidations (`L07`); **24/24** measured local DB/Gateway audit traces (`G12`, `L09` explicitly unmeasured). | [docs/phase-6-eval/RESULTS.md](docs/phase-6-eval/RESULTS.md), [docs/phase-6-eval/metrics_summary.json](docs/phase-6-eval/metrics_summary.json) |
| **Offline fixture matched A/B/C** (6 eligible Pharmacy tasks, order counted once per arm) | Arm A vs C agreement **6/6**, Arm A correctness **6/6**, Arm C correctness **6/6**, serialized UTF-8 context bytes **5,174 → 2,769** (**46.48%** reduction — distinct from provider tokens), **4/4** verified `C_after_correction` withdrawal trials in mixed v1+v2 packs, **0** failed reads. | [docs/phase-6-eval/matched_abc_comparison.jsonl](docs/phase-6-eval/matched_abc_comparison.jsonl) |
| **Offline synthetic cohorts** (`dataset/out/`, Synthea JAR `pending_local_jar`) | `dev` **22/22**, `held_out_v2` **16/16** (labeled regression rerun — previously scored in Phase 5), legacy `matched_regression_v1` **19/19** scored (3 unverifiable legacy approval rows excluded). Labels are isolated from model inputs. | [dataset/out/manifest.json](dataset/out/manifest.json) |
| **Visual & walkthrough assets** | Animated architecture/metrics infographics and verified synthetic UI screenshots across all 3 screens. | [docs/assets](docs/assets) |
| **Connected benchmark CLI** (`--mode connected`) | **Preflight-only** pending explicit live authorization. One earlier Phase 2 P-101 extraction diagnostic validated JSON response parsing locally; that diagnostic alone proves neither a connected multi-agent workflow nor native Meko Observe cloud tracing. | `chartlock-eval --mode connected` (refuses without `--authorize-live` and quota check) |

### Explicit limitations & disclosures
- **Single-account Meko isolation:** ChartLock uses one Meko account and one server-only `MEKO_API_KEY` inside the trusted Rust gateway. Isolation is **application-enforced** (authenticated sessions, patient assignment, role-scoped gateways, PostgreSQL RLS, and canonical digest verification). Provider-enforced multi-account isolation (`G17`, `G18`) is **unavailable** under one account.
- **Local denials vs native Meko traces:** Billing and cross-role denials (`G02`, `G03`, `G06`, `G07`, `G16`) are blocked locally at the Rust gateway *before* contacting Meko (`0` Meko calls) and logged in PostgreSQL `audit_events`. Native Meko Observe cloud traces, live Nebius token/latency measurements, and live Meko self-learning recall remain **unmeasured** until an authorized connected run.
- **Synthetic data only · No clinical validation:** All patients (`P-101`, `P-102`, `SYN-*`), notes, orders, and claims are fictional. ChartLock never diagnoses, prescribes, or clears medications; every workflow requires human review.

## Quick start (offline fixture mode, zero API keys required)

**Requirements:** Docker Desktop (PostgreSQL 16), Rust (`cargo`), Node.js (`npm`), and Python 3.

### 1. Start the interactive web app
```bash
(cd web && npm ci)
./scripts/dev-up.sh
```
- Starts disposable local PostgreSQL 16, runs migrations, seeds synthetic `P-101` and `P-102`, and launches `chartlock-api` (`http://127.0.0.1:8080`), `chartlock-publisher`, and the Next.js workspace at **`http://localhost:3000`**.
- Reset a synthetic patient anytime without touching external services:
  ```bash
  ./scripts/reset-fixture.sh --confirm P-101
  ./scripts/reset-fixture.sh --confirm P-102
  ```

### 2. Connected application

This loopback-only synthetic demo uses one Meko account. ChartLock authenticates three distinct users. The Rust gateway enforces role, patient, purpose and pack assignments. There is no role switcher, comparison coordinator or fixture reset in connected mode. The benchmark command `chartlock-eval --mode connected` is separate and remains preflight-only.

Start Docker and run from the repository root. Use a current Node.js LTS release and a recent Rust toolchain. In the root `.env` or `.env.local`, set `MEKO_API_KEY`, `NEBIUS_API_KEY` and the four `P101_*_DATAPACK_ID` values in `.env.example`. Use dedicated, owner-controlled packs named `p101-clinical`, `p101-pharmacy`, `p101-billing` and `p101-shared-care`. Disable conversation search on the shared-care pack in Meko. Leave all P102 IDs blank unless you have all four corresponding packs. The launcher uses Nebius Token Factory and the configured `NEBIUS_MODEL` or its pinned default. It ignores unrelated database URLs, provider URL overrides and fixture flags. No packs are created or reconfigured automatically.

```bash
(cd web && npm ci)
cargo build --bin chartlock-api --bin chartlock-publisher
python3 -B scripts/connected.py check
python3 -B scripts/connected.py init
```

These steps require no Meko or model requests. The initializer starts an isolated PostgreSQL 16 container named `chartlock-connected-pg`, applies migrations and seeds synthetic data. Its persistent volume is separate from fixtures. Run `init` again to restart a stopped database. Existing approvals, assignments and bindings are preserved. Keep the owner-only files under `.local-state/connected/` private and out of archives.

Use the next commands only with permission to consume provider quota. Each API or publisher start checks the configured pack IDs, names, owner grants and shared-care opt-out. For a standalone read-only check use `python3 -B scripts/connected.py verify --allow-provider`.

```bash
# Terminal 1. API on 127.0.0.1:18081
python3 -B scripts/connected.py api --allow-provider
# Terminal 2. Web app on http://127.0.0.1:13001
python3 -B scripts/connected.py web
```

1. Select Clinical, Pharmacy or Billing. By default each role has its own key. For a local presentation, an owner-only file at `.local-state/connected/demo-password.key` (permissions `0600`) containing a single password enables a shared sign-in after the API restarts. Anyone with that password can sign in as all three roles. Move the file out of that directory and restart the API to restore the original separate keys. On macOS, `python3 -B scripts/connected.py copy-key clinical` copies the configured password for Clinical. Substitute `pharmacy` or `billing` as needed. Clear the clipboard after signing in. Use separate browser profiles for simultaneous sessions or sign out before changing accounts. Never enter a provider key in the browser or show credentials in a recording.
2. Before sharing, check P-101 from Pharmacy. A new chart has unresolved history. In Clinical, extract evidence using Nebius. Review the exact fields, destination and version, then approve only the intended disclosure.
3. After human approval, run `python3 -B scripts/connected.py publish --allow-provider` in a third terminal. This permits the separate worker to process one queued job and can persist and promote the approved fact in Meko. A failed or ambiguous delivery stays unverified. Inspect the result before retrying the same command. Never manually duplicate the memory.
4. Sign in to a fresh Pharmacy session and run reconciliation. Verify the review flag and source. Check Billing's permitted claim and local denial for a clinical note. For an approved correction repeat the worker command and check historical replay. Publishing a correction can leave the old memory in Meko. The gateway excludes it from new decisions.
5. Stop the API and web processes with Ctrl+C and stop the isolated database with `docker stop chartlock-connected-pg`. Keep the volume and local credential directory together. Do not reuse an existing connected DB with a different pack mapping.

For an isolated exercise of the connected HTTP adapters, session cookies, approval, worker, handoff, correction, replay and browser login, use `python3 -B scripts/test-connected.py --browser` after building the binaries and installing Playwright Chromium. It uses a disposable database, generated test credentials and loopback provider doubles. Stop the connected web server first to free port 13001. No production keys are read.

### 3. Reproduce all automated tests & evaluation checks
```bash
# Verify frozen design & evaluation-case checksums
shasum -a 256 -c design-v1.0.sha256

# Install dependencies on the first run before the offline checks
cargo fetch
(cd web && npm ci && npx playwright install chromium)
# Full local rehearsal on disposable tmpfs PostgreSQL:
# 50 Rust tests + Next.js typecheck/lint/build + private-marker scan + 5 Playwright E2E specs
./scripts/test-local.sh --browser

# Offline evaluator + independent scorer + all 20 review probes (14 original + 6 recheck)
cargo build --bin chartlock-eval
./target/debug/chartlock-eval --mode fixture --run-id local-repro --out /tmp/chartlock-repro
CHARTLOCK_WRITE_PHASE5_ARTIFACTS=1 CHARTLOCK_PHASE5_OUT_DIR=/tmp/chartlock-repro CHARTLOCK_EVAL_RUN_ID=local-repro ./scripts/test-local.sh
python3 -B eval/score_phase5.py --dir /tmp/chartlock-repro
CHARTLOCK_REVIEW_DIR=/tmp/chartlock-repro python3 -B -m unittest discover -s docs/phase-5-review -p 'check_*.py'
CHARTLOCK_REVIEW_DIR=/tmp/chartlock-repro python3 -B docs/phase-5-review/recheck_evidence.py

# Python dataset & scorer unit tests + Rust formatting & strict Clippy
python3 -B -m unittest discover -s dataset/tests -v
python3 -B -m unittest discover -s eval/tests -v
cargo fmt --all -- --check
cargo clippy --workspace --offline --all-targets -- -D warnings
```

## Troubleshooting
- **`use scripts/test-local.sh` panic on `cargo test`:** Database integration tests refuse to touch your default database and require a disposable tmpfs PostgreSQL container managed by `./scripts/test-local.sh`.
- **`Refusing to overwrite existing full report` from `chartlock-eval`:** By design, `chartlock-eval` refuses to clobber any directory containing an existing `is_full_report: true` report (including `docs/phase-5-repair` and `docs/phase-6-eval`). Always pass a fresh `--out /tmp/...` directory.
- **Docker port conflicts:** `./scripts/test-local.sh` binds an ephemeral local Postgres port (`127.0.0.1::5432`) and uses `127.0.0.1:18080` (API) and `127.0.0.1:13000` (Next.js) so it does not collide with `./scripts/dev-up.sh` (`8080` / `3000`).

**For contributors** — [System design (v1.0)](ChartLock-design-review.md) · [Visual design system](DESIGN.md) · [Evaluation cases](evaluation-cases.jsonl) · [Phase 6 evaluation report](docs/phase-6-eval/RESULTS.md)
