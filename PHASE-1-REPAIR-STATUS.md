# ChartLock Phase 1 repair status

16 December 2026 · P-101 synthetic workflow · ContextCon Challenge 06

**Ready for local Phase 2 work in fixture mode. The connected Phase 1 gate remains open.** No Phase 2 implementation was started. The application enforces access with a single Meko account. G17 and G18 are unavailable and unverified under this topology.

The final offline run passed 15 Rust tests and one multi-stage Chromium test. This pass used zero Meko Cloud calls, zero Gemini calls and zero external credits. No existing pack, cloud record, grant, setting, developer database, original fixture file or private environment file was modified. No quota or native trace was inspected live. The original [Phase 1 report](PHASE-1-STATUS.md) now labels its historical probe and superseded claims.

## Reproduce the checks

Run from the repository root with Docker running, the cached postgres:16-alpine image, Rust dependencies, the existing web/node_modules and Playwright Chromium installed. This run used rustc 1.100.1, Node 26.14.0, npm 11.21.3 and Next.js 15.3.3. There is no Git checkout metadata here. [The repair manifest](docs/phase-1-repair.sha256) fingerprints 62 source, configuration, lock, synthetic fixture and test inputs separately from the frozen specification.

```sh
shasum -a 256 -c design-v1.0.sha256
cargo fmt --all -- --check
cargo clippy --workspace --offline --all-targets -- -D warnings
./scripts/test-local.sh --browser
python3 -B scripts/run-integration.py
python3 -B scripts/run-integration.py gemini
python3 -B scripts/run-integration.py meko
shasum -a 256 -c docs/phase-1-repair.sha256
shasum -a 256 -c design-v1.0.sha256
```

The three Python commands above are offline plans. Only the replacement script was exercised. The original probe was never executed during repair. The Rust diagnostic binary built with `cargo build --offline --bin chartlock-diagnostic` and refused to run without an authorized target as intended.

| Check | Final observation |
|---|---|
| Frozen design and 50 cases | Both checksums passed before and after. Baseline files and original migration preserved. |
| Rust formatting and all-target Clippy | Passed with warnings denied. |
| `cargo test --offline --workspace -- --test-threads=1` inside the harness | 1 Axum HTTP/SSE test, 11 gateway/database tests, 3 Meko parser and loopback transport tests. 15 passed, 0 failed, 0 ignored. |
| Frontend in web/ | `npm run typecheck`, `npm run lint`, `npm run build` passed. No ESLint warnings. Static bundle marker scan passed. |
| `node_modules/.bin/playwright test` inside the harness | 1 passed, 0 failed, 6.4 s total. Real Next production build, Axum, Postgres and separate worker invocations with fixture adapters. |
| Startup scripts | Bash syntax and `docker compose --env-file /dev/null -p chartlock-fixture -f compose.fixture.yml config -q` passed. The persistent demo was left stopped. The disposable harness exercised the binaries, bootstrap and API reset. |
| Provider diagnostics | Offline defaults and refusal checked. No live request, account validation, model-quality measurement or end-to-end provider proof. |

Use `./scripts/test-local.sh` for Rust only. Direct database tests require the disposable harness. The wrapper starts an auto-removed, loopback-only Postgres container on an ephemeral port with temporary storage and a random database name. Each DB test creates a different database and uses in-memory provider state. Browser tests use a separate database on that disposable server and a run-specific fixture file. The wrapper removes its own file and stops the container on exit. Browser ports are 13000 and 18080. Playwright verifies a per-run instance marker before navigation and restricts requests to the two loopback origins. Do not point Playwright at the demo.

## Local demo

Run `./scripts/dev-up.sh`, then open [the workspace](http://localhost:3000) or [API health](http://localhost:8080/api/health). This launches the isolated fixture Compose project on 127.0.0.1 port 55433 with database chartlock_fixture and its own volume. The earlier chartlock database on 5433 and .local-state/fixture-meko-store.json remain separate. The repaired demo starts with fresh state on first use. It does not import prior approvals.

The launcher runs the explicit `target/debug/chartlock-api --bootstrap-fixture` operation before serving. The server itself never migrates or seeds on startup. Use the clinician's confirmed Reset fixture action or `./scripts/reset-fixture.sh --confirm P-101` only when intentionally removing the local demo workflow. This does not restore assignments or erase provider history. Synthetic fixture memories from prior demo runs can remain on disk. New publication IDs and the current approval index exclude them from subsequent decisions. A reset refuses an active publisher. The fixture login is for a trusted local demonstration only.

## What changed and what the tests established

### Data protection and restart

- The Rust target guard constructs fixture URLs independently of configured database URLs, checks loopback, database name, port and actual connected database, and rejects unsafe fixture paths. Connected runtime databases have distinct names, chartlock_integration and chartlock_live. Neither is provisioned here.
- Additive migration [0002_review.sql](migrations/0002_review.sql) introduces review and delivery evidence, an explicit demo scope, restricted updates and serialization of review-sensitive changes. Clinical content edits require a new version. Bootstrap inserts missing initial records without extending existing assignments, clearing revocations, rewriting existing sources or replacing bindings. A mismatched v1 fixture is refused.
- Both reset paths use the same transaction. Dependencies are deleted through the selected decision IDs. A second synthetic run with the same patient, workflow kind and mode outside the demo scope retained its audit event, decision and dependency. The independent pre-run access event survived too. A lazy reference to the original developer target was rejected before any query.
- Recovery and claim require the originating run mode. Claim also joins the exact approval, patient, fact, digest, policy and pack. A live-mode worker with a recording fake made **zero calls** against queued and interrupted fixture jobs. A competing worker could not take an active job. Releasing the database lock simulated worker loss and allowed a fresh attempt.

### Access and evidence

- Username login, initial clinician selection, session switching and reset are local fixture features. Connected sessions fail closed until trusted authentication is configured. Role changes invalidate mismatched session records. Audit reads check active role, patient, assignment and purpose. Clinical streams require an owned clinical run and matching patient, check authorization before emission and again on delivery, and recheck when idle. Logout and revocation ended open streams. A restarted HTTP server and repeated bootstrap still denied workspace, audit and stream access after revocation.
- G01 and G02 used an allowed administrative lookup and direct calls to the actual clinical workspace, extraction, decision and handoff endpoints as both billing and pharmacy. The denied paths returned 403 with **zero recorded clinical document reads and zero Meko adapter calls**. Billing and pharmacy could not subscribe or reset. G05, G06, G07 and G15 received targeted coverage. The UI reports gateway policy without a hardcoded verification boolean. The client no longer embeds the private marker or the two clinical sentences.
- C04, L01, L02, L03 and L06 exercised the dated discrepancy, rejection, approval, concurrent duplicate submissions and stale reviews. Identical extraction reused the same revision. Both rejected and verified v1 database rows remained byte-for-byte equal after reconnecting and re-extracting twice. A receipt-only change created v2, invalidated the old preview and left the prior published version available to pharmacy. Each newer source revision and a changed pack independently blocked approval. Stale attempts produced zero approval and outbox rows.
- The review binds canonical JSON, patient, version, run, mode, exact quotes, both source IDs, revisions and hashes, audience, fixed destination and policy. Approval recomputes the binding and hashes actual source content inside the transaction with session and reviewer checks. Conflicts reload the workspace and require another human decision. The P-101 validator intentionally accepts only the supported pilot statements and fields. Empty, whitespace, irrelevant, fabricated, wrong-owner, negated and mislabeled family evidence failed validation. C02 and L09 are targeted controls. Expected answer files stay outside retrieval and inference.

### Delivery and pharmacy

- A durable add intent precedes the call. Timeouts, failed reconciliation, an empty eventual listing after timeout, missing exact reads, same text with the wrong ID and unverifiable promotion all stay inactive. Publication requires the exact pack, publication metadata, approved bytes, digest, version and remote ID. There is no inferred ID remapping. Uncertainty stops after five attempts. A crash after intent but before a confirmed add can require manual investigation. This is deliberately conservative.
- L04 injected a timeout after add, then a failed list on restart. The recording fake counted 4 calls after timeout, 5 after the failed list and 10 after recovery, with exactly one add. A separate empty-list retry stopped at 6 calls with one add and no promotion. The missing-read and wrong-ID sequence reached 5 and 8 calls with zero promotes. Three skipped, invisible promotions reached 13, 18 and 23 calls. The next worker pass made no call and the job stayed failed for review. L05 also covered a skipped ID with a matching collective read-back.
- G14, G08 and C05 passed. A fresh conversation originates in pharmacy and targets shared care for retrieval. Search is independently reconciled against the paginated collective list. A stale top ten with 55 distractors still yielded the verified later record. Changing only the remote ID removed eligibility. SQL confirms identity and active digest without supplying the retrieved payload. An unavailable provider remained distinct from successful absence. This exercises a provider failure path, not the full E09 SQL timeout specification.
- Three offline adapter tests include a six-request loopback HTTP server with synthetic JSON-RPC/SSE bodies. They exercise HTTP 200 skips, inserted_ids, updated_ids, skipped_ids, unknown responses, missing promotion and opt-out flags, explicit pagination and user-agent handling. The examples exercise parser assumptions. Actual Cloud shapes, eventual visibility and any provider ID changes still require verification.
- The pre-existing artifact round trip passed locally. The handoff still selects a latest fact and a pharmacy flag independently. Do not use it as version-matched evidence.

### Browser and repair findings

Impeccable context, hardening and craft guidance, PRODUCT.md and DESIGN.md guided the changes. The source detector returned an empty array. Actual renders at 1440, 1024 and 390 px were inspected. The existing typefaces are served from the prior local build's Latin font files. The review offers keyboard-accessible exact JSON and source metadata. The browser checked keyboard focus, reduced-motion preference, document width, mobile audit width, stale conflict refresh, rejection, pending verification, recovery by a restarted worker, verified review, billing allow/deny, and exhausted retries. A failed later run with identical payload text did not reuse the earlier publication. The pharmacy and billing pages lacked the synthetic private marker.

The first frontend run stopped on an unused catch variable. The initial phone render had an internally scrolling audit table despite passing the page-width check. It now uses a compact list on small screens. A subsequent strict locator matched an audit label as well as the pharmacy result, so the browser test now checks the exact result. A reset assertion initially decoded a legitimate pre-run null run ID as a UUID. It now checks both the surviving unscoped event and the unrelated run. All were rerun successfully.

[Synthetic screenshots](docs/repair-screenshots/) include [stale review](docs/repair-screenshots/01-clinical-preview-1440.png), [pending delivery](docs/repair-screenshots/pending.png), [pharmacy review](docs/repair-screenshots/04-pharmacy-review-required-1440.png), [billing](docs/repair-screenshots/05-billing-allow-deny-1440.png), [laptop](docs/repair-screenshots/06-clinical-1024.png) and [failed delivery on mobile](docs/repair-screenshots/failed-390.png). Only clinical views contain the fictional private passage.

## Pending connected verification

The earlier standalone probe reported a memory add and promotion, an artifact round trip and a 35-second Gemini timeout. Preserve that Cloud record. Its payload bypassed the application review transaction. It does not establish G14, L02, G08, trusted grants, an observed native trace or a provider outage. No new clean before-state can be claimed for that pack. AMP suitability remains unknown. Local PostgreSQL is the fallback.

**Only after separate authorization and confirmation of Free-tier headroom**, choose one independent diagnostic per invocation.

- `python3 scripts/run-integration.py gemini --authorized-free-tier` allows one Rust Gemini extraction of the two synthetic local notes, with the pinned model, a 60-second timeout, schema parsing and evidence validation. No automatic retry or Meko operation. This cannot prove indexed retrieval.
- `python3 scripts/run-integration.py meko --authorized-free-tier` allows one Rust inventory GET, checks the four existing name-to-ID bindings and reports shared conversation opt-out as enabled, disabled or unknown. No Gemini, conversation, pack creation, configuration write, memory addition or promotion. Visible inventory does not measure remaining creation slots.

**Proposed single connected application run, all steps pending.** First configure trusted authentication, dedicated connected PostgreSQL state, actual indexed clinical retrieval with a source manifest and an account-wide call ledger. The current process-local budget alone cannot coordinate the API and worker. Verify grants, shared opt-out, existing resource IDs, current free model access and remaining quotas. Stop on unknown prerequisites, insufficient reserves, unexpected responses or a paid requirement.

1. Reuse only the existing P-101 clinical, pharmacy, billing and shared-care packs. Record a fresh, explicitly labeled pre-publication lookup in a new run namespace with the old probe excluded. Do not reset Cloud.
2. Require both indexed clinical hits, matched document IDs, versions, hashes and exact spans. Perform one schema-constrained Rust Gemini extraction and validate it. Stop on timeout or unsupported evidence.
3. Review the exact bytes with the assigned human. Require the recorded approval and outbox entry. Run the separate worker once, verify read-back before promotion and verify collective identity after promotion. Stop on ambiguity.
4. Open a fresh pharmacy session, retrieve the exact approved collective record and compare the rule output. Repeat allowed billing and denied clinical work. Correlate app run and publication IDs, conversation references and timestamps with native Observe in the involved packs. Record missing spans as pending. Measure add-to-promotion and fresh-reader visibility separately.
5. Cap this proposed run at one Gemini generation and 20 total Meko requests, including pagination and failures. Within that cap allow at most two context searches, two knowledge searches, three conversations, one memory add and one promotion. Preserve at least 200 context searches for recording and judging. Track inventory, turns, context, memory searches, knowledge searches, adds, promotions, reads, storage and model tokens separately from actual meter deltas. Record sanitized step, outcome, timing, counts and opaque references only. No transcript, credentials, raw provider errors or private payloads. Stop before exceeding any cap.

## Next handoff

When authorized to start [Phase 2](PHASE-2-PROMPT.md), reproduce the approved fixture and join the exact pharmacy decision to its reviewed fact version before rendering the handoff. Corrections, propagation and historical replay remain untouched. P-102 and the full comparison screens stay in Phase 3.
