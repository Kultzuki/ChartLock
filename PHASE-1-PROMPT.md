# ChartLock Phase 1 · Implementation prompt

**Solo deployment · all phases** — Use the application-only isolation fallback in v1.0. One Meko account and one server-only key. Do not require other accounts. Keep the key inside the trusted Rust gateway. Give each agent only typed operations and enforce the authenticated app role, patient assignment, action and fixed pack mapping before retrieval. Only the separate publisher worker can request publication of a verified approved outbox entry. No raw MCP passthrough. Use distinct app sessions. The same Meko account can see private memories, so verify collective membership and active approved digest before pharmacy consumption. Demonstrate allowed billing work and zero clinical calls on denial. Explicitly report application enforcement and leave provider-only G17/G18 unverified outside the solo milestone.

You are the implementation agent for ChartLock, ContextCon Challenge 06. Work in `/Users/gifty/Coding/ChartLock`. Implement and verify Phase 1 now. Deliver working software, a polished first screen, reproducible tests and a short handoff. Keep the Free tier as the baseline. A possible Standard upgrade is optional. Do not wait for it or spend money.

## 1. Read and preserve the design

Read `AGENTS.md`, `README.md`, `ChartLock-design-review.md`, `Meko-integration-notes.md`, and all 50 cases in `evaluation-cases.jsonl`. Check the current tree for work already done. Run `shasum -a 256 -c design-v1.0.sha256` before and after. Keep the baseline and its checksums intact. Record new implementation notes separately.

The primary gate is section 9's first Cloud integration milestone. Add a working, carefully designed P-101 care workspace so the same workflow can be demonstrated and tested visually. Limit the work to one patient and this single workflow. Defer P-102, the full correction graph, the full audit and access comparison screens, the large dataset and the benchmark campaign. Preserve the interfaces those later phases will need.

### Existing local configuration

The owner will paste only `MEKO_API_KEY` and `GEMINI_API_KEY` in the existing root `.env`. Inspect `.env.example` for variable names. Never display, replace, commit or copy the private file into images or frontend builds. Preserve the existing ignore rules and private permissions. Check presence by variable name only, without printing values. Treat empty configuration as unset. Configure the local database, generate the session secret and resolve the four pack IDs yourself when authorized. Do not ask the owner for additional API keys.

Keep `CHARTLOCK_MODE=fixture` as the safe default. Provide separate documented invocations for `integration` and `live` with per-process overrides. Run the authorized Free-tier checks explicitly, including one real Gemini extraction and a connected P-101 workflow when available. Never load the root secrets into the frontend or forward the entire environment to Docker services. Use separate per-process configuration and exclude secret files from Docker build contexts.

## 2. Build one complete case

Use two fully fictional, dated P-101 notes. The earlier note records no known allergies. A later note describes a reported rash after penicillin and includes a unique unrelated synthetic marker. Use the proposed order from the design. Keep expected answers outside search documents and model inputs. Show “Synthetic data · For demonstration only.”

1. Start a fresh pharmacy session before sharing. Display “History unresolved” when the lookup succeeds without an approved fact. Treat unavailable, restricted and failed sources separately. Never infer that a medicine is safe.
2. In the clinical session, show both source excerpts with dates, document versions and links. A proposed fact must retain the patient's identity, uncertainty and evidence reference. Reject unsupported claims.
3. Show a human reviewer the exact approved fields, recipients and what stays private. Rejection makes zero shared writes. Approval authorizes disclosure of this version only. Keep clinical verification independent. Block stale approvals, double submits and revoked assignments.
4. Save approval and enqueue publication in one database transaction. A separate worker checks the approved digest and publishes only that payload to the patient's shared-care pack. Reconcile interrupted writes before retrying. Persist enough state to survive a restart.
5. In a new pharmacy session retrieve the approved version through the Meko adapter. No prior conversation, shared model state or SQL payload may supply the missing answer. Check the active version and digest. Show the evidence-backed “Review required” flag for the demo rule. Revalidate versions and permissions before committing and delivering the result.
6. In a separate billing session, allow a claim-status lookup and deny a clinical-note request before fetching private data. Record a sanitized local denial. Verify protected content never reaches billing HTML, API responses, model inputs, logs or progress events. Use distinct server-authenticated demo sessions. A client-side role selector cannot authorize access.

## 3. Implementation boundaries

- Rust workspace with Axum, Tokio, Serde, tracing, SQLx, reqwest and rmcp. Use a persisted state machine, scoped operations and two processes for API and publisher. Next.js App Router, TypeScript, Tailwind and shadcn/ui for the website. Use the existing package manager or pnpm for a fresh project. Keep one small model interface. No added agent framework.
- Default to `fixture` with local PostgreSQL and deterministic synthetic provider responses. No cloud, paid API or LLM key needed to run this workflow. Reuse the real policy checks, state transitions, database, worker and UI. Label fixture results visibly. If Docker is unavailable, diagnose it, allow an existing local PostgreSQL connection and continue all independently runnable work.
- Include real LLM inference in Phase 1. Start with Google AI Studio using server-only `GEMINI_API_KEY` and `LLM_MODEL=gemini-3.8-flash`. Verify free access on the configured project before use. Test a synthetic P-101 extraction with schema-constrained JSON, then validate patient, subject, negation, uncertainty and source spans in Rust. Keep the provider away from credentials, policy decisions and publication. If no key or free access is available, finish fixtures and report the live check pending. DeepSeek is a possible alternative only if selected later. Do not enable billing or switch providers silently.
- Provide opt-in `integration` checks for real Meko. Distinguish fixtures, connected checks and fully live inference in the UI and report. Do not silently fall back, fabricate traces or imply fixture extraction is a real model. Adaption and large Synthea generation are deferred.
- Supply migrations, reproducible seeding, health checks, a local startup command, a reset limited to local fixture data and a short setup guide. Keep credentials outside the repository or in ignored server-only files, load only the credentials each process needs and provide empty examples. Never print secrets or request them in chat.

## 4. Free-tier Meko checks

Start with a read-only inventory if credentials are configured. The historical Free dashboard showed 1/10 packs used. Reuse mapped pack IDs. Only the four P-101 packs belong in Phase 1 — clinical, pharmacy, shared-care and billing. Reserve the existing default for private AMP if verified. Preserve the tenth slot. No disposable packs, destructive resets, automatic developer-chat capture or bulk evaluation. Never provision, invite others, spend credits or publish to Cloud without applicable authorization. Use a dry-run manifest for missing resources. Human disclosure approval still applies.

- Configure server-only `MEKO_API_KEY`, `DATABASE_URL` and four P101 datapack IDs. Generate session secrets locally.
- Set `User-Agent: chartlock/0.1` for REST and MCP. Verify grants, note upload and indexing, shared-care conversation search opt-out, direct memory addition with a sanitized conversation ID, exact-ID promotion within that same pack and fresh pharmacy retrieval of verified collective content. Keep even temporary shared content safe for all viewers. Check skipped IDs on HTTP success. Reconcile duplicates and read through pagination when necessary.
- Measure promotion readiness and reader visibility separately. Correlate native Observe traces with run IDs and application events. Check where cross-pack spans actually appear. Show missing provider evidence as pending. Verify gateway billing exclusion and shared-care read-only behavior using harmless synthetic controls. Keep app denials distinct from provider denials.
- Check AMP availability, exclusive access, networking, TLS, grants and row policies when configured. Local PostgreSQL is the approved fallback. Track provider calls per account, including retries, with a small explicit integration budget and a stop before exhausting reserves. No background polling loops without limits.
- If credentials or permissions are missing, finish the local workflow, UI, tests and dry-run setup. List each blocked connected check and the minimum missing configuration. Phase 1's Cloud gate remains pending until demonstrated.

## 5. Make the first screen exceptional with Impeccable

Use the installed [Impeccable](https://github.com/pbakaus/impeccable) skill at `.agents/skills/impeccable/SKILL.md`. Read its instructions before UI work and use the local version's supported commands. Avoid reinstalling it or changing global configuration. Never claim a skill ran without evidence.

Use `$impeccable init` for product context and `$impeccable shape` to plan the review flow, then implement. Run `$impeccable critique`, `$impeccable audit`, fix findings and finish with `$impeccable polish`. Capture the implemented visual system with `$impeccable document`. Use the equivalent commands on other supported clients. Keep generated design context separate from the frozen engineering baseline.

**Art direction** — A calm, modern clinical record reader. Open directly into Priya's case. Give the chart identity, signed-in role, synthetic status and actual data mode a quiet but unmistakable place. Use warm white surfaces, dark ink typography, a deep teal accent, amber for unresolved evidence and restrained red for important errors. Choose highly legible type, tabular dates, crisp alignments, deliberate whitespace and fine rules. Avoid generic dashboard tiles, decorative gradients, glass panels, oversized headings and excessive badges.

**Signature interaction** — On desktop, arrange a narrow dated timeline, a central source reader and a focused disclosure preview. Selecting either record highlights the matching sentence. Make the difference between “No known allergies” and “Reported rash” easy to spot. Show the exact outgoing wording beside the original, recipients and uncertainty before approval. Keep the decision controls clear, keyboard reachable and protected from repeat clicks. Never ship the source reader to an unauthorized session. On phones use a single-column review sequence with clear back navigation and no horizontal scrolling.

Design loading, empty, rejected, pending, verified, failed and access-denied states. Use real workflow state. Stream progress only. Preserve focus, accessible labels, visible focus indicators, text alongside color, readable contrast and reduced motion. Keep useful copy at normal zoom. No dead controls, invented metrics, landing page or fake success animations.

## 6. Verify and hand off

- Implement and run C04, G14, L01, L02, G08, C05, G01 and G02 in fixture mode plus targeted tests for stale approvals, duplicate clicks, restart and ambiguous publication. Report G17 and G18 as unavailable under one account. Test the corresponding gateway denials separately. Mark unrun checks pending. Leave L07, L08 and L10 for the correction milestone.
- Run Rust formatting, lint, tests, frontend type checks, lint, production build and browser tests. Exercise rejection and approval in separate clean fixture runs. Inspect actual rendered screens at 1440, 1024 and 390 pixels wide. Check keyboard operation, no clipping, session separation and absence of the synthetic private marker outside clinical. Save representative synthetic-only screenshots and fix visual issues.
- Write `PHASE-1-STATUS.md` with exact start/test commands, working URLs, completed cases, screenshots, Meko calls consumed, verified and pending provider checks, design review findings, remaining blockers and the next milestone. End with what I can open and test immediately. Do not claim the connected milestone passed if only fixtures ran.
