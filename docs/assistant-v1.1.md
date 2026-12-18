# ChartLock 1.1 · Private, cited drafts

An additive revision to the frozen 1.0 workflow. The original design, cases, decisions, approvals and publisher protocol remain unchanged. Synthetic demonstration only. No clinical use.

## What changed

The care workspace can now summarize the selected record, explain a decision or prepare a private draft without creating a new medical fact. Ask ChartLock appears below the selected patient's name. Asking a question does not run a new pharmacy reconciliation. Run the existing pharmacy check after sharing or correcting a record.

| Role | Examples | Allowed evidence |
| --- | --- | --- |
| Clinical | Summarize visits, What changed since the last visit?, Draft a handoff | Selected visit reasons and reaction history, signed corrections, proposed order and current review metadata |
| Pharmacy | Summarize medication, Explain the alert, What is missing? | Proposed order and current pharmacy evaluation. Pending changes and outdated results cannot supply a prior alert. |
| Billing | Summarize claim, What paperwork is missing?, Draft a payer follow-up | Claim identifier, status, visit date and required administrative fields |
| All three | Explain the latest decision, Why was access denied?, Tell me more | Current role-specific decision, recent supported denial for that principal, or a fresh detailed version of the last supported question |

Expand a source label to compare the wording with its evidence. An assistant handoff stays in the clinician's workspace. The existing handoff action still requires the reviewed publication and a current pharmacy decision. A payer follow-up is never sent automatically.

## Why use extractive generation

An invented fact in a fluent summary could undo the privacy and evidence checks in the main workflow. Rust prepares source-linked short and detailed passages from permitted fields. The model selects, orders and chooses the level of detail. It returns only passage indexes and detail flags. Rust refuses invented indexes, duplicate selections, extra fields and drafts that omit a required passage. The original untrusted question, prior answers, login keys and full chart are excluded from this composition call. The separate Compare notes action still uses the clinical extraction adapter on authorized synthetic notes. Its v2.1 prompt aligns date, category and exact quote requirements with the unchanged evidence validator.

The question router supports a limited English vocabulary. It rejects unsupported requests before retrieval. The detail follow-up reuses the last topic and fetches fresh evidence. There is no general chat history. No answer is saved to shared memory. In fixture mode the assistant uses a deterministic local selection. In connected mode each new question uses one model call. Revision checks use local authorized reads only.

## Boundaries and tests

POST `/api/patients/{patient_id}/assistant` accepts `session_id`, `question` and an optional `check_revision`. The session ID must match the authenticated principal. It cannot authenticate a request. The gateway rechecks assignment, role and source revision after model inference. Browser state is discarded across identity or patient changes. An open answer is rechecked on window focus and every 15 seconds. A change in a different browser can take until the next successful check to appear. Source references, answer digest and usage go into the local audit trail. A model call does not create a Meko trace or independently verify a new shared memory. Pharmacy explains the existing verified workflow result.

Related frozen cases include C01, G01, G02, G05, G07, L07 and L08. The new tests add separate coverage for stale in-flight answers, changed sources, unrelated billing stability, out-of-scope questions, hallucinated citations and private drafts on mobile. G17 and G18 remain unverified with a single Meko account. Isolation is enforced by the app.

Run `./scripts/test-local.sh --browser` and then `python3 -B scripts/test-connected.py` to exercise the offline and simulated connected paths. Both use temporary databases. The second command uses local provider doubles. The connected web server uses the development cache in `web/.next`. Builds and production starts use `web/.next-production` so a test build cannot overwrite the running demo's JavaScript.
