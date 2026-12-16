# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Next.js App Router, TypeScript, Tailwind CSS, shadcn/ui, connected to a Rust (Axum/Tokio/SQLx) API and separate Publisher worker backed by PostgreSQL and Meko Cloud.

## Users

- **Primary (Phase 1):** Assigned hospital clinicians (e.g., Dr. Meera Nair, MD) reconciling contradictory allergy/reaction records at transitions of care and deciding what bounded fact may be shared with Pharmacy.
- **Secondary:** Assigned hospital pharmacists (e.g., Arjun Patel, PharmD) verifying proposed medication orders in a fresh session using only approved shared-care evidence and reviewed clinical rules; and billing specialists (e.g., Kavita Rao, CPC) checking administrative claim status without access to clinical notes.

## Product Purpose

ChartLock helps a clinician and a pharmacist compare dated clinical records, approve and share a single minimal, evidence-linked finding through Meko shared memory, and review medication orders without exposing unrelated private clinical details—while keeping billing staff scoped strictly to administrative claim work. Success in Phase 1 means an authorized clinician can inspect conflicting P-101 records, approve or reject an exact bounded disclosure, observe durable publication, and verify that a fresh pharmacy session transitions from "History unresolved" to an evidence-backed "Review required" alert while billing succeeds on claim status and is denied clinical access before retrieval.

## Positioning

Unlike generic chart summarizers or shared-chat bots that mix private clinical notes into a single context window, ChartLock enforces strict server-side role/patient boundaries, keeps raw clinical prose private, requires explicit human disclosure approval over exact serialized fields before a separate publisher worker promotes a fact into Meko collective memory, and treats an empty lookup as "History unresolved" rather than medication safety.

## Operating Context

- Hospital transition-of-care medication reconciliation demonstration (HackerEarth ContextCon Challenge 06 — Medical Record Management).
- Single-account solo deployment with application-level gateway enforcement, synthetic patient P-101 (Priya Sharma), and three explicit runtime modes (`fixture`, `integration`, `live`).
- All records are synthetic (`Synthetic data · For demonstration only.`). No autonomous prescribing, medication clearance, or clinical validation claims.

## Capabilities and Constraints

- **Confirmed Phase 1 capabilities:** Dated clinical record timeline, interactive clinical document reader with verbatim evidence highlighting, side-by-side conflicting sentence comparison, exact shareable-field preview (audience, outgoing payload, what stays private, independent clinical verification notice), approve/reject controls with stale-source and duplicate-submit protection, SSE publication progress, fresh pharmacy reconciliation (`History unresolved` vs `Review required`), authorized billing claim lookup + denied clinical note request, and role-scoped decision/audit history.
- **Binding constraints:** Open directly into P-101's Care Workspace (no marketing landing page). Never ship clinical source text or private markers to Pharmacy or Billing sessions. Never substitute fixture results silently for live results. Never allow a client-side role selector to override server-authenticated sessions.
- **Deferred to later phases:** Patient P-102 similar-name control, full correction propagation graph (`L07`, `L08`, `L10`), full side-by-side Access Comparison screen, and full Decision Timeline ("What changed?") screen.

## Brand Commitments

- **Name:** ChartLock.
- **Voice:** Calm, precise, clinical, transparent about uncertainty and boundaries.
- **Confirmed brief constraints:** Warm neutral alabaster canvas (`#F7F7F2`), low-profile light navigation, crisp white focal cards with `1px` hairline borders and `10–12px` radii, restrained botanical pine/sage primary accent (`#34594D`, `#E8EFE8` wash), amber for unresolved/discrepancy/review-required states, emerald for verified delivery and allowed claims, restrained crimson for declined/error states, everyday readable dates, plain language with technical details behind progressive disclosure, and generous whitespace. No generic dashboard tiles, decorative charts, glass panels, eyebrow kickers, or fake metrics.

## Evidence on Hand

- Frozen system design: `ChartLock-design-review.md`
- Product walkthrough: `README.md`
- 50 acceptance cases: `evaluation-cases.jsonl`
- Synthetic P-101 fixtures: `fixtures/p101/` (`note-v1-pcp.txt`, `note-v2-er.txt`, `proposed-order.json`, `claim-status.json`, `reference-penicillin.txt`, `manifest.json`)
- **Absences not to fabricate:** No real patient data, no clinical validation claims, no provider-level multi-account isolation results (`G17`/`G18` unavailable under single-account solo deployment).

## Product Principles

1. **Absence of evidence is never evidence of safety:** An empty lookup is explicitly "History unresolved," never "no allergies."
2. **Exact-bytes disclosure consent:** Clinicians always see the exact outgoing fields, recipients, and excluded private text before approving.
3. **Zero hidden leakage:** Unauthorized roles never receive clinical text in HTML, JSON, SSE streams, or audit views.
4. **Honest runtime provenance:** Fixture, integration, and live modes—plus model/provider attribution—are always visibly labeled.

## Accessibility & Inclusion

- WCAG AA contrast (≥4.5:1 body, ≥3:1 large text), full keyboard operability, visible focus indicators, text paired with color for every status, `aria-live="polite"` for SSE progress updates, `prefers-reduced-motion` support, and responsive layouts at 1440px, 1024px, and 390px with zero horizontal overflow.
