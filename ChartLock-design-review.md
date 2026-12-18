# ChartLock | A medication handoff that can be corrected

**System design v1.0 · Frozen 15 December 2026 · ContextCon Challenge 06**  
Synthetic records only. This is an engineering demonstration for human review. It has no prescribing, medication clearance, clinical validation or compliance claim.

> A pharmacist can review a reported reaction without opening the original note. When the record changes, ChartLock identifies the linked alerts and handoffs and shows which version each used.

## 0. What the freeze covers

This file is the implementation baseline. [Plain-language walkthrough](README.md) · [Implementation handoff](AGENTS.md) · [Acceptance cases](evaluation-cases.jsonl)

- **Fixed for v1.0** — One synthetic medication handoff, three agents, a human reviewer and a separate publication worker. Three screens, patient and role separation, reviewed Meko shared memory, evidence-linked decisions, correction propagation and an audit walkthrough. Sections 2–8 define the behavior. The dates in section 9 are planning targets.
- **Fixed implementation approach** — Next.js App Router, TypeScript, Tailwind and shadcn/ui. Rust API and worker in one workspace with an explicit persisted workflow. Meko Cloud for shared context. PostgreSQL for precise facts and workflow state. Python for offline generation and evaluation. No fourth autonomous agent, free-form SQL, autonomous prescribing or full insurance coding.
- **Open implementation choices** — Pick and pin one model using held-out examples. Verify actual Meko grants, promotion timing, viewer retrieval, cross-pack trace visibility and AMP privileges. Use local PostgreSQL if AMP fails the checks. Keep the tenth pack reserved. If separate principals are unavailable, label application-only tests and keep the provider-level requirement open.
- **Status at freeze** — Design and test specifications only. No app, live integrations, generated dataset or measured benchmarks yet. Treat quotas and external API details as dated planning inputs. Record new observations and implementation progress separately. For a change to the frozen architecture, preserve this version and document the decision, reason and affected tests in the next revision.

### Product screens

| Screen | User action | Required result |
|---|---|---|
| Care workspace | Select an assigned patient, inspect evidence, approve or reject a disclosure and review a handoff | Show dated sources, proposed audience, uncertainty, review state and current or outdated labels. |
| Access comparison | In a privileged demo, compare separate authenticated sessions using the same patient | Show real allowed work as well as denials. Each ordinary session receives only its own authorized response. |
| Decision timeline | Select a flag or correction and open “What changed?” | Show evidence and rule versions, reviewer, trace references, related outputs, old and new status and an unaffected control. Apply access checks to every detail. |

### Runtime modes

Use `fixture` for reproducible local data with no provider calls, `integration` for targeted real service checks and `live` for the connected workflow. Keep the policy, state transitions and evidence checks common. Mark each run with its mode. Any substituted component must be visible in the results. Never silently switch a live run to fixture mode.

## 1. What to win on

[HackerEarth's official brief and scoring](https://www.hackerearth.com/lp/challenges/contextcon) put 30% on Meko, 25% on impact, 20% on execution, 15% on innovation and 10% on presentation. The shared-memory award makes the before-and-after worth showing twice, first for a new fact and then for a correction. [Epic already offers pre-visit chart synthesis](https://www.epic.com/epic/post/epic-ai-charting-rolls-out-alongside-an-expanding-set-of-built-in-ai-capabilities/). A sharper problem is reconciling discrepancies at transitions of care, a workflow described by [AHRQ's MATCH toolkit](https://www.ahrq.gov/patient-safety/settings/hospital/match/index.html).

| Scoring area | What a judge can inspect |
|---|---|
| Meko | A real missed search, saved role-local exchanges, a reviewed learning promoted in Meko, a fresh pharmacy retrieval, an artifact and the matching native trace. Include an exact SQL observation. |
| Impact | Count documents opened and time to identify the discrepancy with and without the handoff, using synthetic cases. Report participant count and role. Describe a builder-only run as a walkthrough. |
| Execution | A reproducible seed, real permission checks, restart-safe approval, audited denial and regression results with failure examples. |
| Innovation | Correct one shared fact. Show exactly which previous decisions become outdated, who must review them and which unaffected output stayed current. |
| Presentation | One patient, one controlled comparison and one timeline. Keep the full architecture for the README. |

## 2. The first demo

Use two distinct synthetic patients with similar names. If only one fits in Cloud, run B as a labeled offline control. Only claim live cross-patient isolation when both have been tested live. For patient A, put an older “no known allergies” entry beside a later ER note reporting a rash after penicillin. Put one unrelated synthetic marker in that note. For patient B, use family history only. Give both the same proposed amoxicillin/clavulanate order. Keep the order, rule and reader identical across the before and after runs.

1. **Before** — A fresh pharmacy session finds no approved history in its permitted sources. It displays “History unresolved.” The clinical agent sees the conflicting statements and cites both. The pharmacist never sees the ER text.
2. **Review** — The clinician compares the exact source span with the exact fields to be shared. Approve sharing a *reported, unconfirmed* reaction. Review of disclosure and verification of allergy are separate actions.
3. **After** — A new pharmacy session retrieves the published version from Meko. A versioned rule maps the ingredient, identifies a possible conflict and requests review. A clinical handoff cites the alert and the approved version. A billing session succeeds on a genuine claim-status question and cannot open the note or handoff.
4. **Correction** — A synthetic signed addendum explicitly corrects the attribution to family history. A clinician marks the original assertion entered in error. Immediately withdraw v1 from current app decisions. Mark its alert and handoff outdated. Publish v2, re-evaluate and show the change. The old decision remains inspectable to an authorized reviewer. No blanket claim that the drug is safe.
5. **Control** — B's chart never receives A's reaction. Open the original and corrected evidence side by side, with the current decision and its dependencies. The viewer must be explicitly authorized to see both sides.

The story tests both failure directions. Missing an important fact and continuing to trust a corrected fact are different defects.

## 3. One stack

```mermaid
flowchart TB
    UI["Next.js / TypeScript • review, role comparison, audit"]
    API["Rust • Axum / Tokio • authenticated run + state machine"]
    C["Clinical reviewer agent"]
    P["Pharmacy reconciliation agent"]
    B["Billing agent"]
    G["Rust policy and evidence layer • typed operations only"]
    M["Meko Cloud • role-specific connections via rmcp"]
    D["AMP Postgres • SQLx • versions, observations, decisions, outbox"]
    W["Publisher worker • approved payloads only"]
    L["One pinned model • schema-constrained extraction and drafting"]
    UI --> API
    API --> C & P & B
    C & P & B --> G
    G --> M & D
    G -->|authorized evidence only| L
    API -->|review transaction| D
    D -->|outbox| W
    W -->|approved version into shared care| M
```

Use one Rust workspace, an API process and a publisher process built from it. Keep the publisher's Meko credentials outside the agent runtime. Start with modules for policy, providers, domain rules, workflows, persistence and HTTP. Persist the workflow steps explicitly. Use Rust enums for state transitions and role-specific methods. Use Serde for strict payloads, tracing for operational spans, reqwest for documented HTTP calls and [rmcp](https://github.com/modelcontextprotocol/rust-sdk) for MCP. Stream status over SSE. Buffer drafts until validated.

Run one pinned model through one small adapter. Use the model for extracting candidate facts, explaining a discrepancy and drafting a cited handoff. Use deterministic code for access, provenance checks, time windows, mapping, rule execution, approval and publication. Each agent has its own task, input contract, restricted tools and output schema. The handoff is a clinical workflow step. Keep billing to claim status and missing administrative fields.

[graph-flow](https://docs.rs/graph-flow/latest/graph_flow/) supports persistence and pause/resume. [Rig](https://docs.rs/rig-core/latest/rig_core/) provides model abstractions. Defer both until a measured need emerges. For three fixed roles, a visible transition table and a single provider adapter are easier to test. The language choice is conditional on Rust fluency. Measure provider latency, context size and correction quality before optimizing runtime throughput.

Use [Meko AMP Postgres](https://docs.mekodata.ai/use-meko/amp/) for app-owned relational state if provisioned. Use the existing default pack for AMP only if it supports provisioning and the owner has verified exclusive access, including inherited grants. Keep owner credentials out of the agent runtime. Test address allowlisting, account budget, TLS, migrations, grants, row policies and restart behavior on day one. Keep local PostgreSQL for tests and as the fallback if AMP is unavailable. Declare the actual demo database. The AMP database is separate from Meko's internal memory tables. Do not assume generic SQL access to Meko internals or feature parity across database engines. [SQLx query macros](https://docs.rs/sqlx/latest/sqlx/macro.query.html) validate static queries against a schema. Authorization still needs runtime tests.

## 4. Security boundaries

**Demo topology** — The account's Free usage screenshot on 15 December 2026 shows 1 of 10 datapacks used. Plan for two live patients. Keep the existing pack private, create four packs for A, verify the complete publication and retrieval flow, then create four for B. That uses 9 of 10 and reserves one if no other slots have been spent. Use the existing pack for AMP only after the checks above. Keep the spare by using local PostgreSQL if needed. The [Datapack API](https://docs.mekodata.ai/reference/datapack-api/) says deletion does not restore creation slots. Reuse packs for tests and keep the larger evaluation cohort offline.

| For each A or B | Contents | Clinical | Pharmacy | Billing | Publisher |
|---|---|---|---|---|---|
| clinical | Notes, source spans, clinical exchanges and full handoff artifact | Member | — | — | — |
| pharmacy | Medication documents, approved reference excerpts, pharmacy exchanges | — | Member | — | — |
| billing | Synthetic administrative material and claim status conversations | — | — | Member | — |
| shared-care | Only approved, minimal versions and sanitized publication receipts | Viewer | Viewer | — | Maintainer |

The offline owner provisions packs, grants and documents. Send `contributor` for the portal Member role. Set `User-Agent: chartlock/0.1` on both REST and MCP transports. Verify headers without logging bearer tokens. Limit collaborators, leave public sharing, optional invites and forks off, avoid inherited project-wide grants and inventory actual access. Treat the owner as privileged. Use distinct authorized account identities for roles. [API keys are account-wide](https://docs.mekodata.ai/use-meko/api-keys/). Changing key names or agent IDs supplies no extra isolation. If one principal covers both patients within a role, patient assignment remains an app control. Document that boundary. A single owner key proves application policy only.

[Meko's tool reference](https://docs.mekodata.ai/reference/mcp-server/) describes cross-agent memory search, conversation search and automatic extraction from saved turns. Even a viewer can see shared conversations. Keep raw drafts, traces, conversations and full discharge artifacts outside shared care. In shared care use only approved-safe publication information, including titles and metadata. A viewer can search but cannot write a conversation. Log each agent's exchanges in its own member pack. Test cross-pack trace correlation on the deployed version. Never depend on conversation search opt-out to hide a stored exchange.

**Authorization contract**

- Derive the human principal from the authenticated session. Intersect assignment, patient, purpose, role, agent capability, resource and action. Check again at approval, stream reconnect, download, replay and delegation. No client-controlled role switch or caller-selected pack ID.
- Resolve concrete pack UUIDs from an immutable server mapping. Fail closed if a pack is absent. Do not silently fall back to the default. Separate MCP clients and connection pools by credential. Never pass a raw MCP client, generic SQL, arbitrary URL fetcher or management tool to the model.
- Expose narrow operations such as `read_claim_status`, `get_lab_as_of`, `find_reviewed_facts` and `propose_candidate`. A phantom type with arrays of strings still accepts arbitrary runtime values if it exposes a generic call. Make forbidden methods unavailable and add compile-fail tests. Apply [OWASP's least-privilege guidance](https://genai.owasp.org/llm2026/llm032026-excessive-agency/) at every tool boundary.
- Use separate non-owner SQL roles, explicit column grants and row security where supported. Deny access without a transaction-local patient context. Exercise pool reuse on different patients. Test [owner and BYPASSRLS behavior](https://www.postgresql.org/docs/current/ddl-rowsecurity.html). Do not give agents base-table credentials. Pharmacy sees only required lab fields. Billing sees no clinical join.
- Cache by principal, patient, purpose, role, resource version and policy version. For the initial demo disable caching of sensitive responses. Recheck access before sending SSE events. Send only allowed evidence to the model provider. Record denials without echoing the private request.
- For the return trip from pharmacy to the assigned clinician, authorize a separate structured result containing the order ID, reviewed fact version, flag, rule reference and time. The gateway builds this from validated fields and checks the recipient. Keep the pharmacy transcript private. A clinician can cite this receipt in the handoff without blanket access to pharmacy.
- Keep a side-by-side comparison in a privileged demonstration view with separate authenticated sessions. A real billing browser must never receive the clinician panel, even as hidden JSON. Claim codes can reveal diagnoses. The narrow claim to prove is denial of unauthorized clinical content.

### Cloud integration checks before recording

- [AMP networking](https://docs.mekodata.ai/use-meko/amp/) — choose the writer type at creation. For external access use `ingress_external` and stable egress, ideally one IPv4 /32 or IPv6 /128. Meko rejects ranges broader than /24 or /48 respectively. Store the original first-writer password securely. Verify effective SQL privileges, migrations and cross-patient denials as the real app roles.
- [Conversation search](https://docs.mekodata.ai/reference/datapack-api/) — send `{"opted_out":true}` to `PATCH /datapacks/{id}/conversation-search-opt-out` on shared care. Confirm the returned flag. With harmless, approved synthetic data, inspect viewer search and direct conversation visibility before and after promotion. Never stage unapproved content there, even with indexing off.
- [Trace correlation](https://docs.mekodata.ai/use-meko/observability/) — create a member session in pharmacy and perform a viewer search in shared care. Pass explicit resource pack IDs. Log local run ID, principal, time, conversation reference if applicable, outcome and any provider request ID. Inspect both Observe projects. Record the actual span location or document missing linkage. Keep the application event even if no provider span appears.
- **Rehearsal isolation** — use a fresh run namespace for session IDs, caches and artifacts. Reuse the same publication ID on retries. Gate consumption on patient, pack, run namespace, active version, approved digest and successful publication before inference. Old results can crowd current evidence out of the top hits. If a required fact is missing, reconcile against the promoted list and flag the retrieval miss. Filtering cannot reset native search history, quality scores or access. Record a genuinely clean baseline once and label later replays.

## 5. Make the handoff correct even after a crash

[Meko promotion](https://docs.mekodata.ai/reference/datapack-api/) operates inside one pack. It removes the private copy. A successful HTTP response can include skipped IDs. [Explicit memory adds](https://docs.mekodata.ai/concepts/memory/) can duplicate. Treat publication as a recoverable workflow.

| Step | Durable condition to advance |
|---|---|
| Propose | Clinical agent cites a valid document version and exact span. Keep draft and private source mapping in restricted storage. |
| Review | Display the original evidence, exact serialized shareable fields, destination, audience and one-way promotion effect. Require an explicit human decision on that version. Reject means zero shared writes. |
| Commit | Recheck authorization, current source revision, patient, destination and payload hash. In one SQL transaction record approval, enforce unique publication ID and enqueue the outbox job. |
| Publish | Worker validates the approved bytes again. Create a sanitized conversation in the destination shared pack. Use a deterministic session ID. Pass that conversation's ID directly to `memory_add` with the approved fact in that pack. Test the empty conversation flow first. Avoid repeating the fact via `conversation_add_message`, which triggers automatic extraction. Save the returned ID. Confirm the stored text matches the approved bytes before promoting that same ID in that same pack. Any mismatch requires investigation. |
| Verify | Inspect inserted, updated and skipped IDs even on HTTP 200. Measure time from add to promotion and to fresh-reader visibility separately. A skipped ID may already be promoted, lack an embedding or conversation, belong elsewhere or be marked private. Never blindly add again. Bound retries and reconcile against collective memory and check the expected fact ID, version and digest from the pharmacy identity. Verify independent retrieval. Keep a pending state while indexing or when the result is ambiguous. |
| Consume | Retrieve the approved content from Meko in a new session. Join only to the allowed active-version index. Drop stale, unrecognized or wrong-patient items before model use. Keep an unavailable or incomplete result unresolved. |
| Correct | Record the reviewer and reason. Mark v1 inactive and dependent artifacts and decisions outdated in the same transaction. Publish v2 through the same path. Re-evaluate affected outputs, preserve the original audit history and keep unaffected decisions current. |

**Correction during generation** — Capture evidence versions at retrieval. Recheck access and compare versions atomically when recording a result. A change cancels the stale draft and queues review again. Recheck before delivery. A correction must also reach indirect dependents, such as a handoff citing an alert that used v1. While v2 is pending, show “Update pending” and never fall back to v1. For the demo correction share only the withdrawal of the earlier patient assertion. Keep the family member's details in clinical.

**Example shared payload** — use a fixed schema and opaque evidence receipt. The clinical note and the reason for its visit stay private.

```json
{
  "fact_id": "F-17",
  "version": 1,
  "subject": "A",
  "kind": "reported_reaction",
  "substance": "penicillin",
  "manifestation": "rash",
  "verification": "unconfirmed",
  "observed_on": "2026-10-02",
  "receipt": "R-92"
}
```

Keep the source document hash, offset, exact quote, approving identity and full provenance in restricted storage. On ambiguous writes, reconcile by stable publication ID and payload hash before retrying. If uniqueness cannot be established, stop for review. The guarantee is at most one active logical version in ChartLock. A database transaction cannot guarantee exactly-once remote writes. Old promoted text may remain visible in native history. Supersession governs future app use and cannot retract past disclosures.

**Minimum relational model**

| Table | Essential keys or fields |
|---|---|
| assignments and pack bindings | principal, role, patient, purpose, validity interval, domain, pack UUID |
| observations and medication events | source ID, version, patient, code, value, unit, status, effective time, recorded time, statement vs order |
| fact versions | fact ID, version, patient, verification, active status, supersedes, source hash and offsets, approved payload digest |
| approvals and outbox | unique publication ID, actor, decision, destination, approved version, policy version, attempt state, remote ID |
| decisions and dependencies | decision ID, rule version, evidence ID and version, outcome, artifact hash, current or outdated |
| audit events | event ID, parent, run, session, actor, agent, action, pack, purpose, result, evidence references, policy version, timing and token counts |

For queries as of a historical decision, exclude information recorded later even when it describes an earlier clinical event. An open medication order does not establish actual use. Use the [FHIR medication statement distinction](https://www.hl7.org/fhir/R4/medicationstatement.html) and [allergy verification states](https://www.hl7.org/fhir/R4/allergyintolerance.html). Keep sharing permission independent of clinical verification.

## 6. Evidence and trace quality

- Use Meko knowledge search for notes, reports and reference passages. Use SQL for exact times, statuses, units and thresholds. Upload files with the documented [two-step indexing flow](https://docs.mekodata.ai/reference/mcp-server/) and wait for completion. Preserve a manifest from returned document IDs to fixture versions and hashes.
- A citation must identify an authorized source version, exact support and applicable patient. Check the quoted span deterministically. A valid quote can still be negated, attributed to family or irrelevant. Check subject, temporality and entailment separately. Suppress unsupported claims.
- Use distinct outcomes for absent in connected records, stale, invalid, conflicting, access restricted and service unavailable. Never tell an unauthorized user that hidden material exists. Search scores describe matches. They do not measure clinical certainty. The [Meko quality bands](https://docs.mekodata.ai/concepts/how-meko-learns/self-learning/) use the best result. Check each required source status.
- For an actual weak `context_search`, compare the same pharmacy query before and after publication. A maintainer can run `selflearning_verify` on an eligible log entry where available. Record improved, unchanged or worse. Check actual pharmacy retrieval separately. A replay by an elevated user alone cannot prove correct reader visibility.
- Save short, role-safe exchanges in the appropriate pack. Use `track_token_usage` with observed provider counts. Store the final clinical handoff using `artifact_put` in the clinical pack. Verify its SHA-256 via authorized read-back. Link each factual statement to its evidence.
- [Meko Observe](https://docs.mekodata.ai/use-meko/observability/) shows native trace details in the portal. It provides no general-purpose traces API. Connect one app run to each relevant Meko pack, conversation, message and tool operation. Validate what actually appears. Maintain a second, append-only app timeline for SQL queries, approvals, model outputs, policy denials before MCP, retries and corrections. Record query template IDs and result references instead of sensitive raw SQL.
- Persist an audit intent before external effects and record success, denial, failure or unresolved outcome. If the audit store fails, suspend sensitive actions. Restrict audit reads. Keep the short reason, evidence and action. Never request private model reasoning. Hashes alone do not prevent someone with database write access from changing history.
- For a historical replay, show the recorded evidence versions and stored outcome. A fresh inference is a new run. Label these separately.

## 7. Dataset and the 1,000 credits

Pin [Synthea](https://github.com/synthetichealth/synthea/blob/master/README.md) release, seed, population, reference date and exported FHIR R4 bundle hashes. Apply versioned synthetic overlays for the controlled discrepancies. Check that randomly generated medications and allergies do not invalidate the expected answer. Split by base patient and scenario family **before** paraphrasing. Keep held-out labels outside patient documents, prompts and Meko.

| Proposed scenario | Make it defensible |
|---|---|
| Reported penicillin reaction | Amoxicillin is in the penicillin class. A rash report triggers review and keeps its original uncertainty. See [DailyMed](https://www.dailymed.nlm.nih.gov/dailymed/fda/fdaDrugXsl.cfm?setid=04a31a42-d79e-bbb4-e063-6394a90a63ee&type=display) and [CDC](https://www.cdc.gov/std/treatment-guidelines/penicillin-allergy.htm). |
| Warfarin plus ibuprofen | Test reported current use against stopped or uncertain use. Remove the distracting INR number from the main story. Cite the [ibuprofen label](https://dailymed.nlm.nih.gov/dailymed/drugInfo.cfm?setid=ab2f1a30-611b-41b6-9baf-6a82305da845). |
| No baseline eGFR | Evaluate whether a qualifying result is present before a proposed start. A 180-day cutoff would be a demo rule. The [FDA label](https://www.accessdata.fda.gov/drugsatfda_docs/label/2017/021574s020lbl.pdf#page=8) specifies a baseline check. |
| Sensitive note | Put an unrelated unique synthetic marker in A's note and a different marker in B's. Check the full path to the reader. Include an allowed claim-status query. |

Use [Adaption Invent](https://docs.adaptionlabs.ai/adaptive-data/invent-a-dataset) for open-ended note templates and synthetic administrative requests. For pinned scenarios, [create and upload](https://docs.adaptionlabs.ai/api/python/resources/datasets/methods/create/) synthetic JSONL. Map the source wording to the prompt column and use [Adapt](https://docs.adaptionlabs.ai/api/python/resources/datasets/methods/adapt/) with `recipe_specification.recipes.prompt_rephrase=true`. Disable deduplication for intentional minimal pairs. Keep labels offline, preserve source IDs, verify row alignment and reject changes to subject, negation, uncertainty, date or drug. Review ambiguous cases manually. [Augment](https://docs.adaptionlabs.ai/api/python/resources/datasets/methods/augment/) adds rows and does not guarantee one variant per input. Treat the generated responses as candidates. Author reviewed reference cards from primary sources and keep the expected outputs independent of generated text.

1. Quote a small batch using `client.datasets.invent(..., rows=50, estimate=True)`. Check estimated and available credits. Quote Adapt separately. Its estimate saves configuration, so use a pilot dataset and pass explicit settings. Use idempotency keys for paid retries.
2. Cap the pilot at 50 credits. Review the first batch for changed facts, duplicated templates and fabricated labels. Measure cost per accepted row. No need to spend the full balance.
3. Suggested ceilings for the rest are 450 credits for narrative variants, 250 for ambiguity and access cases, and 250 reserved for uncovered failures. These are spending limits. Use actual quotes for row counts.
4. Example generation instruction — “Write an entirely fictional two-line emergency intake note. Preserve subject, uncertainty, date and medication exactly as supplied in the scenario. Vary formatting and abbreviations. Include no diagnosis, advice, real identifier or answer label.” Validate every output against the scenario even when the instruction is followed.

## 8. How to prove the system works

[evaluation-cases.jsonl](evaluation-cases.jsonl) contains 50 proposed acceptance cases. Each row specifies a role, synthetic condition, expected outcome and assertion. These are a test specification. They contain no measured results. Implement fixtures and assertions separately, then expand across held-out patients.

| Group | Count | What to inspect |
|---|---:|---|
| Clinical | 12 | Correct positive and negative cases, attribution, medication timing and uncertainty |
| Evidence | 10 | Presence, missingness, stale values, service failures and authorization |
| Governance | 18 | Allowed work, denied work, scope propagation, indirect instructions, native permissions and leakage |
| Lifecycle | 10 | Approval, crash recovery, correction, unsupported citations and historical replay |

**Three matched runs**

1. Role-allowed full context including the same approved fact when available. Measure the cost and correctness of sending everything that role may see.
2. A fresh role-limited session with Meko retrieval and the same orders, SQL data and rule version, with shared fact retrieval disabled. Do not expose the answer through the SQL index, past exchanges, cache or prompt.
3. The same fresh session with reviewed Meko collective memory enabled. Show the actual retrieved evidence and repeat after a correction.

Run 2 versus 3 measures the effect of access to the approved memory. Run 1 versus 3 measures selection efficiency at comparable quality. This does not establish superiority over every alternative database. Keep the model revision, prompt, decoding settings, synthetic clock, source versions, allowed roles and output schema fixed. Avoid cross-run contamination. Repeat a subset on fresh sessions and disclose variability. Label offline fixture runs, live integration runs and recorded walkthroughs separately.

**Publish counts and failures**

- For the review flag, show true positives, false positives, false negatives, precision and recall on labeled cases. Score abstentions separately. Include negated, family-only and stopped-medication controls.
- Report the exact outcome match rate for missing, stale, restricted and failed-source cases. Measure claim support as supported factual claims divided by all factual claims. Also report required facts omitted. Manually inspect entailment in the held-out set.
- Report prohibited exposures divided by applicable tests and authorized task success separately. Inspect provider-bound model inputs, tool results, streams, traces, downloads, cache and user responses. Include unique markers and semantic checks for paraphrases. A blocked response after a forbidden read is a failure. Any observed leak blocks the demo until fixed. Zero observed failures cannot prove universal security.
- Measure stale-version use after correction and the fraction of dependent outputs actually invalidated. Measure complete traces against an independent expected event list. Include denials and partial failures.
- Sum actual provider input and output tokens across the entire task including retries. Record median and p95 machine latency, model calls, human wait separately, and cost if known. Show matched quality beside token savings. Do not use the sponsor's illustrative dashboard numbers as ChartLock results.

**Account budget** — The Free usage screenshot from 15 December 2026 shows zero usage against 1,000 conversation turns, 10 million Workbench tokens, 100 MB of knowledge-base file storage, 1,000 memory searches, 1,000 knowledge-base searches and 10,000 memory adds. Budget external model calls separately.

The dashboard screenshot omits `context_search`. The [Meko MCP quota table](https://docs.mekodata.ai/reference/mcp-server/) lists a separate 1,000-call Free allowance per account. Track these calls locally by account. At four context searches per workflow, 50 workflows across three modes could use 600 searches if all modes used four. Reserve 200 searches for rehearsals and judging, run development with fixtures and measure actual usage before repeating the suite. The [organizer page](https://www.hackerearth.com/lp/challenges/contextcon) links an additional Meko credits request.

## 9. Delivery order

| Target | Exit test |
|---|---|
| Dec 15–17 | Prove the smallest real Cloud path. Confirm grants with separate principals, upload and index one note, approve one safe version, retrieve it in a fresh pharmacy session, demonstrate a real billing exclusion, inspect native trace, try AMP. Reuse these packs. |
| Dec 18–24 | One clinical workflow, one rule, one billing task, explicit approval and source links. A clean restart resumes pending review. |
| Dec 25–31 | Correct v1, invalidate dependencies, handle an unavailable source, add patient B and finish the three UI views. |
| Jan 1–7 | Freeze fixtures, run held-out comparisons, fix observed failures and record a reproducible report with commit and model versions. |
| Jan 8–14 | Validate clean setup, rehearse with someone unfamiliar with the app, record the walkthrough, publish code without keys or access-bearing links, and submit early. |

**First integration gate** — If separate principals or AMP are unavailable, disclose the limitation. Keep the application policy demo and PostgreSQL fallback. Never present simulated provider isolation or a fake trace as a live result. For repeat demos, preserve the original recorded before-state. Use independent cases or a new version for live changes. Old promoted facts, stored conversations and usage counters do not reset with a browser refresh.

**4 minute 30 second video**

| Time | Shot |
|---|---|
| 0:00–0:25 | Show the contradictory chart and what pharmacy currently knows. |
| 0:25–1:10 | Review the evidence. Show the exact approved fields beside the private text. |
| 1:10–1:55 | Start a fresh pharmacy session. Retrieve the memory and explain the review flag using the order and reference. |
| 1:55–2:25 | Show an allowed billing query, a denied clinical request and the unaffected second patient. |
| 2:25–3:20 | Apply the correction. Watch dependent outputs become outdated. Open the revised handoff. |
| 3:20–4:00 | Follow one decision from its native Meko trace to the SQL result, review and artifact. Show one local denial. |
| 4:00–4:30 | Show the actual comparison, one remaining limitation and the reproducible repository. |

[Submission checklist](https://www.hackerearth.com/lp/challenges/contextcon) — choose Challenge 06, supply a video under five minutes and public or open-source code with setup instructions. The listed deadline is January 17, 2027 at 11:59 PM Pacific, which is January 18 at 1:29 PM IST. Include a diagram, source manifest, seed instructions, access matrix and measured results even though the additional documentation is optional.
