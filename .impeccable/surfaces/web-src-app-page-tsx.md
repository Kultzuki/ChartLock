---
version: 1
slug: "web-src-app-page-tsx"
primary_target: "web/src/app/page.tsx"
related_targets: ["web/src/components/workspace"]
---

# Surface Brief: ChartLock Care Workspace (Redesign)

- **Scope:** Complete UI/UX redesign of the ChartLock web application (`web/src/app/page.tsx` and workspace components across Clinical, Pharmacy, Billing, and Activity views).
- **Mode:** Operate (code-led)
- **Audience:** First-time judges with no medical or engineering background (must understand patient, issue, sharing status, and next action within 5 seconds) and hospital clinicians, pharmacists, and billing staff operating transition-of-care workflows.
- **Job:** Compare two dated visit notes, surface an unconfirmed penicillin reaction discrepancy, inspect and approve or decline exact bounded sharing with Pharmacy while keeping full clinical notes private, verify fresh Pharmacy reconciliation, and demonstrate Billing access boundaries.
- **Constraints:** Local synthetic fixtures only, zero external font fetches (use self-hosted fonts in `web/src/app/fonts/`), zero private clinical markers in Pharmacy/Billing DOM or static client bundles, preserve all repaired Phase 1 backend behavior and canonical review bindings, responsive across 1440, 1280, 1024, 768, 390, and 360px.

## Direction contract

- **THESIS:** ChartLock owns the **Privacy Boundary Workspace**—a calm, single-decision-at-a-time clinical interface where two dated visit summaries visually converge into one compact, inspectable shared update—refusing the dense three-column EHR/technical-spec wall and generic KPI dashboard templates.
- **OWN-WORLD:** Committed deep-teal header anchor (`#0D4F56`) over a cool alabaster-mist canvas (`#F4F6F7`), crisp white elevated focal cards (`#FFFFFF`) with hairline borders (`#DDE3E7`), soft tinted private-boundary surfaces (`#EEF3F4`), warm ochre discrepancy highlights (`#9A4A06` / `#FFF8EB`), forest emerald verified delivery (`#146338` / `#EDFBF2`), restrained crimson denials (`#9E1C22` / `#FEF2F2`), Plus Jakarta Sans UI typography with Newsreader reserved for verbatim clinical notes inside slide-over source drawers and JetBrains Mono tucked inside progressive-disclosure details. Raised by challengers: generous negative space and scale contrast (`variable-font-specimen`), crisp hairline tabular alignment in details (`japanese-high-density-web`), single-task focal commitment (`pop-culture-shelf`), unmistakable decision-point wayfinding (`wayfinding-cartography`), disciplined centered grid armature (`crouwel-grid-specimen`), and hard-half visual contrast between paired visits and shared-vs-private zones (`cassette-j-card`).
- **STORY:** Within five seconds, the visitor identifies Priya Sharma, sees two dated visit notes ready to compare alongside the proposed antibiotic, clicks one clear action ("Compare notes"), sees the plain-language discrepancy across paired dated cards, opens the original note on demand without cluttering the screen, reviews exactly what Pharmacy will see vs what stays private, and approves or declines sharing with clear delivery verification and role-scoped Activity history.
- **FIRST VIEWPORT:** Single compact header (`ChartLock`, role switcher "View demo as", Activity drawer trigger, Demo options menu) over a centered `max-w-[1080px]` workspace opening directly into Priya Sharma's identity bar (name, readable DOB, ref P-101, "Demo · Fictional patient", current sharing status), the prominent single-decision focus card with one dominant teal primary button ("Compare notes" / "Review what to share"), the paired dated visit cards ("12 Apr 2026 · Clinic visit" and "2 Oct 2026 · Emergency visit") with "Read original note" triggers, and the compact proposed medication card nearby.
- **FORM:** Contemporary Consumer Health Summary (Privacy Boundary Workspace), candidate 4 of 7, `seed:1dd60b9036a10353`.
- **FINISH:** "unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"
