<p align="center">
  <img src="docs/assets/hero-banner.svg" alt="ChartLock — Patient Context, Governed (Powered by Meko)" width="100%" />
</p>

# ChartLock

**A hospital team needs to share one piece of a patient's story. What happens if that piece turns out to be wrong?**

ChartLock is a working web application for ContextCon Challenge 06. It helps a doctor and a pharmacist compare records, share a reviewed finding, and correct the work that depended on it—while Billing staff can still do their jobs without opening the medical file.

**Connected demonstration · synthetic records only.** Doctor, Pharmacy and Billing sign in separately. The Rust gateway enforces access, Meko holds approved shared memory, Nebius prepares cited drafts, and PostgreSQL records decisions. No prescribing, medication clearance or clinical validation is claimed.

[Start the connected app](#run-the-connected-demo) · [Connected verification and limits](docs/connected-verification.md) · [Offline test report](docs/phase-6-eval/RESULTS.md)

## Demo access for judges

**Universal demo password for Doctor, Pharmacy and Billing** — `test123` (lowercase, no spaces).

On the computer running the [connected demo](#run-the-connected-demo), open [ChartLock](http://127.0.0.1:13001). Select a role, leave the prefilled username unchanged, enter `test123` and select **Sign in**. Sign out before switching roles. The link works only on the host computer.

On the prepared P-101 chart, try these three checks without changing the approved report.

1. **Pharmacy** — Select **Check shared history** and wait for the check to finish. The result should be **Review required**.
2. **Doctor** — Select **Summarize visits** to compare the two cited notes. Open **Decisions** to inspect the approved report and handoff.
3. **Billing** — Select **Refresh claim**, then **Check access**. The claim is visible and the emergency note stays private.

This public password is for synthetic demo records only. Anyone with access to the app can sign in as Doctor and approve changes. Keep the demo on loopback.

## Ask ChartLock

In Ask ChartLock, choose **Summarize visits**, **Summarize medication** or **Summarize claim**. Expand any source label to inspect the evidence. Try a suggested question or ask “Tell me more” after an answer. The assistant uses the selected role’s records and keeps drafts private. A clinical handoff draft never triggers approval or sharing.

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

The operator runs the separate publisher, which saves only the approved information in the patient's shared Meko folder. It verifies the stored version. Pharmacy checks again in a fresh session. The original doctor chat can be closed. The pharmacist can still find the report because the system saved it for authorized readers.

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
| My Access | What can my role read and do? Open separate browser profiles to compare the three roles. |
| Decision timeline | Why did this alert appear, who approved the information, and what changed later? |

<table>
  <tr>
    <td align="center" width="33%">
      <img src="docs/assets/screen-care-workspace.png" alt="ChartLock Care Workspace — Verified sharing" /><br/>
      <sub><b>1. Care Workspace</b> · Conflicting notes &amp; exact privacy preview</sub>
    </td>
    <td align="center" width="33%">
      <img src="docs/assets/screen-access-comparison.png" alt="ChartLock My Access — Role permissions" /><br/>
      <sub><b>2. My Access</b> · Allowed work vs. blocked requests (0 reads)</sub>
    </td>
    <td align="center" width="33%">
      <img src="docs/assets/screen-decision-timeline.png" alt="ChartLock Decision Timeline — Decision history" /><br/>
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
| PostgreSQL | Keeps exact lab values, dates, permissions, versions and links between evidence and the work that used it. This release uses PostgreSQL 16 in Docker. |
| Python, Synthea and Adaption | Prepare imaginary patients, varied writing styles and test cases before the demonstration. Expected answers are kept separately. |

### Meko words in everyday language

- A **datapack** is a folder with an access list. Each patient gets clinical, pharmacy, billing and shared-care folders.
- A **knowledge base** is the searchable collection of source documents, such as visit notes and reviewed reference material.
- A **conversation** is a saved exchange inside the relevant team's folder. It can contain sensitive information.
- **Memory** stores a short fact for later. **Promotion** makes that fact available to members of the same folder. ChartLock creates an approved copy in shared care so the full clinical note stays in clinical.
- An **artifact** is a saved output such as a handoff. A **trace** records steps that led to an output. ChartLock adds its own records for approvals, database checks and denials that happen before Meko is contacted.
- **Learning** here means a later session can use newly approved information. We can repeat a previously unsuccessful search and see whether it improved. This workflow does not retrain the model.

## Architecture & data boundaries

<p align="center">
  <img src="docs/assets/architecture-flow.svg" alt="ChartLock Governed Context &amp; Correction Flow" width="100%" />
</p>

```mermaid
flowchart LR
  UI["Next.js Web UI\n(3 screens: Care, My Access, Timeline)"] -->|Authenticated session cookie| API["Trusted Rust API & Scoped Gateways\n(Clinical · Pharmacy · Billing)"]
  API -->|Transaction-local RLS| PG[("PostgreSQL 16\n(Notes, Orders, Claims, Approvals,\nOutbox, Dependencies, Audit)")]
  API -->|Outbox entry only after\nhuman SHA-256 approval| PUB["Separate Publisher Worker\n(chartlock-publisher)"]
  PUB -->|Single server-only Meko key| MEKO["Meko Context Layer\n(Meko Cloud)\n4 packs/patient + private default"]
  API -->|Scoped read-only\ncollective check| MEKO
  API -.->|Connected mode\nNEBIUS_API_KEY placeholder| LLM["LLM Adapter\n(Nebius DeepSeek-V4.1-Flash-1017)"]
```

### Role & access matrix (application-enforced under single-account Meko)

| Role / Component | Permitted reads | Permitted writes | Denied before retrieval (`0` clinical reads, `0` Meko calls) |
|---|---|---|---|
| **Clinical** (`clinician_1`, assigned) | Patient clinical notes, discrepancies, proposed orders, approved shared facts, clinical handoffs, own timeline & historical replay | Clinical extractions, human disclosure approvals/rejections, signed addendum withdrawals, clinical handoffs | Billing claim details; other unassigned patients (`G04`/`G09`) |
| **Pharmacy** (`pharmacist_1`, assigned) | Proposed medication orders, verified approved shared-care facts (exact `fact_id`, `version`, canonical SHA-256 digest), reviewed rules | Pharmacy order evaluations (fresh sessions) | Raw clinical notes (`G07`), private narratives, shared-care writes, Billing claims, clinical progress streams |
| **Billing** (`billing_1`, assigned) | Administrative claim status (`CLM-101-8842`) only | Billing claim status check | Clinical notes (`G02`), shared-care memory (`G03`), clinical progress streams `/api/events/stream` (`G06`), delegated clinical reads (`G16`) |
| **Publisher Worker** (`chartlock-publisher`) | Approved `publication_outbox` rows only | Idempotent Meko `memory_add` → `memory_promote` → collective read-back verification (`published_verified`) | Never alters clinical notes or approves disclosures |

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
| **Offline test suite with PostgreSQL** (`CHARTLOCK_MODE=fixture`, `llm_calls=0`) | **48/48** applicable frozen acceptance cases pass (`G17`, `G18` unavailable under one Meko account); **0/17** unauthorized exposures (`G12` omitted as policy-escalation check); **0/2** active stale-version uses (`L07`/`L08`; `L10` omitted as historical replay); **2/2** recursive dependent invalidations (`L07`); **24/24** measured local DB/Gateway audit traces (`G12`, `L09` explicitly unmeasured). | [docs/phase-6-eval/RESULTS.md](docs/phase-6-eval/RESULTS.md), [docs/phase-6-eval/metrics_summary.json](docs/phase-6-eval/metrics_summary.json) |
| **Offline fixture matched A/B/C** (6 eligible Pharmacy tasks, order counted once per arm) | Arm A vs C agreement **6/6**, Arm A correctness **6/6**, Arm C correctness **6/6**, serialized UTF-8 context bytes **5,174 → 2,769** (**46.48%** reduction — distinct from provider tokens), **4/4** verified `C_after_correction` withdrawal trials in mixed v1+v2 packs, **0** failed reads. | [docs/phase-6-eval/matched_abc_comparison.jsonl](docs/phase-6-eval/matched_abc_comparison.jsonl) |
| **Offline synthetic cohorts** (`dataset/out/`, Synthea JAR `pending_local_jar`) | `dev` **22/22**, `held_out_v2` **16/16** (labeled regression rerun — previously scored in Phase 5), legacy `matched_regression_v1` **19/19** scored (3 unverifiable legacy approval rows excluded). Labels are isolated from model inputs. | [dataset/out/manifest.json](dataset/out/manifest.json) |
| **Visual & walkthrough assets** | Animated architecture/metrics infographics and verified synthetic UI screenshots across all 3 screens. | [docs/assets](docs/assets) |
| **Connected application** | P-101 recovery from existing approved collective memory, fresh Pharmacy retrieval, clinical handoff, verified download and replay, role-specific summaries and Billing denial. | [Connected verification](docs/connected-verification.md) |

### Boundaries

One server-only Meko key is confined to the trusted Rust processes. Access is application-enforced. G17 and G18 remain unverified. A Meko conversation reference does not prove a native Observe trace. The connected benchmark CLI performs preflight only. The Phase 6 video shows an earlier interface and includes test-mode scenes. The 48 applicable cases and the exposure counts in that recording are offline results.

## Run the connected demo

Use Docker with PostgreSQL 16, Rust and Cargo, Node.js with npm, and Python 3. Run these commands from the repository root. This is the sole interactive demo. Offline fixtures are restricted to disposable tests.

1. Create a private root `.env` using [.env.example](.env.example). Supply one Meko key, a Nebius key and the four P101 pack IDs. Use dedicated owner-controlled packs named `p101-clinical`, `p101-pharmacy`, `p101-billing` and `p101-shared-care`. Disable conversation search for shared care. P102 is optional and requires all four corresponding packs. Check account limits before starting. No packs are created automatically.
2. Start Docker. Install dependencies and check local settings.

```bash
(cd web && npm ci)
python3 -B scripts/connected.py check
```

3. Start the API and production frontend. This permits provider requests, including pack checks at startup. At first initialization, enter `test123` to match the judge demo. Later starts reuse the owner-only file at `.local-state/connected/demo-password.key`. Never reuse this public demo password for other accounts.

```bash
./scripts/dev-up.sh --allow-provider
```

4. Open [ChartLock](http://127.0.0.1:13001). Select Doctor, Pharmacy or Billing, then enter the same demo password. Sign out before changing roles or use isolated browser profiles. The API runs on port 18081. Use the exact loopback hostname shown.
5. On a new chart, start in Pharmacy and check shared history. In Doctor, compare the two notes and review the exact disclosure. After human approval, use a second terminal to publish one queued item.

```bash
python3 -B scripts/connected.py publish --allow-provider
```

6. In a fresh Pharmacy session, check shared history again. In Doctor, save the handoff and inspect Decisions. In Billing, refresh the claim and select Check access. For a correction, review and approve the signed withdrawal, run the same publisher command and check Pharmacy again. The previous version stays historical. A correction changes the persistent demonstration state.
7. Stop with Ctrl+C. To stop the database use `docker stop chartlock-connected-pg`. Preserve the data volume and private state directory together. Do not repoint a connected database to different packs.

If a delivery exhausts retries and already has a saved memory ID, inspect the failed record before requesting a read-only provider verification with `python3 -B scripts/connected.py recover --allow-provider`. This checks one eligible failed delivery and records a successful match locally. It never adds or promotes a memory. Leave mismatches on hold for review.

## Automated verification

Build the binaries before running tests. The browser smoke test uses port 3000 and simulated providers with a disposable database.


```bash
# Verify the public cases and the frozen design when available locally
if test -f ChartLock-design-review.md; then
  shasum -a 256 -c design-v1.0.sha256
else
  grep '  evaluation-cases.jsonl$' design-v1.0.sha256 | shasum -a 256 -c -
fi

# Install dependencies on the first run before the offline checks
cargo build --bins
docker pull postgres:16-alpine
(cd web && npm ci && npx playwright install chromium)
# Full local rehearsal on disposable tmpfs PostgreSQL:
# API and browser runs use isolated local HTTP doubles and synthetic test data
python3 -B scripts/test-connected.py --browser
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
- **Docker port conflicts:** `./scripts/test-local.sh` binds an ephemeral local Postgres port (`127.0.0.1::5432`) and uses `127.0.0.1:18080` (API) and `127.0.0.1:13000` (Next.js) separately from the connected app.

**For contributors** — [Visual design system](DESIGN.md) · [Evaluation cases](evaluation-cases.jsonl) · [Phase 6 evaluation report](docs/phase-6-eval/RESULTS.md)
