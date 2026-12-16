# Phase 3 · Two patients, three roles and an auditable decision

Implement this phase in ChartLock. Read PHASES.md and follow its shared instructions, including the solo-account policy, UI review, verification and handoff. Start from PHASE-2-STATUS.md and the current code. Preserve the working P-101 correction.

**Demo goal** — A judge can see why a clinician, pharmacist and billing user get different answers, verify that a similarly named patient stays unaffected and follow a decision from evidence to correction.

## Work

1. Add fictional P-102 with a similar name, distinct identifiers, independent private markers, family history only and the same proposed order. Add dated assignments and independent pack mappings for each patient. Search for hardcoded P-101 assumptions in handlers, fixture adapters, SQL, storage, cache keys, frontend state, sessions and tests. Scope everything by patient and mode. Test pooled connections, switching patients while a fetch is in progress and a session limited to P-101.
2. Use local P-102 fixtures first. When authorized and capacity is verified, reuse or provision only the four planned P-102 packs. Preserve the default and the spare. If unavailable, label the P-102 evidence offline. Never put both patients in a single shared search pack. Record the actual scope of live tests.
3. Finish Access Comparison. Only a privileged demonstration view may compare independently authenticated app sessions. Show each role's legitimate work and a denied action. Never serialize privileged content to ordinary sessions, including hidden page data, errors, downloads or streams. Prevent session reuse between columns. Apply the original caller's scope to delegated requests. Keep the comparison usable on mobile.
4. Finish Decision Timeline. Link role-appropriate sources, disclosure review, Meko retrieval, SQL result references, rule version, alert, verified clinical artifact, correction, invalidations and replacement in chronological order. Distinguish a gateway denial before retrieval from a Meko event. Provide a clear record of an unavailable trace. Use verified provider references only. Hide restricted metadata and reauthorize every link, replay and stream.
5. Use Impeccable to integrate the three screens into one coherent product. Within the timeline offer before-sharing, after-sharing and after-correction snapshots. Show why the decision changed and the unaffected control. Keep history separate from fresh evaluation. Preserve accessible navigation, visible patient and role identity, source highlighting and synthetic mode indicators.
6. Test real role-specific conversations and Meko trace correlation where authorized. Collect only minimal safe exchanges. Automatic extraction must never turn an unreviewed statement into an active fact. Track observed usage. Check the app's scoped audit alongside Meko Observe where possible.

## Exit evidence

Run G01–G16, Phase 2 regressions and browser tests. Check marker and semantic leakage across rendered output, API payloads, server events, model inputs, application logs, artifact downloads and audit links. Assert zero clinical retrievals for blocked requests. Include assignment revocation, contradictory embedded instructions and a successful billing task. Mark G17 and G18 unavailable with one account. Save screenshots and write PHASE-3-STATUS.md for PHASE-4-PROMPT.md.
