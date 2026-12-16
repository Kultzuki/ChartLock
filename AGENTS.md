# ChartLock implementation handoff

**Solo deployment · all phases** — Use the application-only isolation fallback in v1.0. One Meko account and one server-only key. Do not require other accounts. Keep the key inside the trusted Rust gateway. Give each agent only typed operations and enforce the authenticated app role, patient assignment, action and fixed pack mapping before retrieval. Only the separate publisher worker can request publication of a verified approved outbox entry. No raw MCP passthrough. Use distinct app sessions. The same Meko account can see private memories, so verify collective membership and active approved digest before pharmacy consumption. Demonstrate allowed billing work and zero clinical calls on denial. Explicitly report application enforcement and leave provider-only G17/G18 unverified outside the solo milestone.

**ContextCon Challenge 06 · Design v1.0 frozen 15 December 2026**

Read [README.md](README.md) for the product story, then [ChartLock-design-review.md](ChartLock-design-review.md) for the authoritative v1.0 design and [evaluation-cases.jsonl](evaluation-cases.jsonl) for acceptance criteria. Earlier chat proposals are superseded. The checksum manifest [design-v1.0.sha256](design-v1.0.sha256) covers the design and case specifications. From this directory, run `shasum -a 256 -c design-v1.0.sha256` to detect changes. Keep progress, actual test results and integration discoveries separate from this baseline. Record material design changes in a new revision with rationale and affected cases.

## State at freeze

The workspace contains planning documents and 50 proposed cases. No backend, website, generated patient bundles, runnable test suite, cloud provisioning or benchmark results are established. Inspect the current workspace before continuing. This handoff supplies project context and grants no new external account permissions.

## Build the first complete workflow

1. Start with one synthetic patient, P-101, and one contradictory pair of notes. Keep labels outside the model inputs. Use synthetic data exclusively. Implement the Rust workflow, scoped interfaces, patient assignment and evidence checks with fixture adapters. Model a fresh pharmacy session before sharing. Expected result is unresolved history.
2. Make the first connected check small. Use the intended P-101 clinical, pharmacy, shared-care and billing packs. Verify safe publication, direct memory addition, promotion, fresh pharmacy retrieval and a gateway billing denial with one Meko account. Record sanitized evidence and observable trace locations. Check AMP suitability early. Use local PostgreSQL if those checks fail. If credentials are unavailable, continue the fixture work and explicitly mark live checks pending.
3. Require an authorized reviewer to approve the exact shared bytes. Test rejection, stale approval, retry after ambiguous delivery and recovery after restart. Only the publisher can request publication through the gateway. Keep private material out of shared conversations and logs. Verify the fact from a fresh pharmacy session with no prior transcript or SQL shortcut.
4. Connect the reviewed pharmacy flag to a clinical handoff. Apply a signed synthetic correction, block the old fact immediately, invalidate direct and indirect dependents, recheck in-flight work and replay the original decision as historical. Test a correction arriving between retrieval and commit. Leave unrelated outputs unchanged.
5. Add P-102 as a similar-name control after A works. Finish the three screens. Compare real allowed and denied requests, show a provider trace alongside the app timeline and run the matched evaluations in design section 8. Report actual results by mode and disclose failed checks.

**First acceptance subset** — C04, G14, L01, L02, G08, C05, G01, G02, L07, L08 and L10. Record G17 and G18 as unavailable under one account. A fixture pass cannot establish provider isolation.

## Preserve these decisions

- Three task-specific agents. The clinical agent prepares handoffs. Human approval and a separate publisher are distinct from the agents. Never let model output authorize access or prescribe treatment.
- Rust API and worker, one model adapter, Meko Cloud, PostgreSQL, Next.js and offline Python. Model selection and provider-dependent behavior remain open. Use the fallback and verification rules in the design.
- Four packs per patient plus the existing private default pack, with the tenth slot reserved. Do not create throwaway packs for test runs. The usage screenshot is a dated planning input. Recheck actual remaining capacity before connected work.
- Keep credentials and private payloads out of source control, client bundles, trace metadata and test reports. Stream progress only. Every read, approval, decision, correction and denial needs an authorized audit record.
