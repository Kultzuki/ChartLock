# ChartLock · Complete product redesign before Phase 2

Implement the redesign in this repository. Work through the actual Next.js app, its interaction states, responsive layouts and browser tests. Deliver working code, rendered evidence and a handoff. Stop before Phase 2. This brief supersedes the old art direction and three-column layout in DESIGN.md and prior phase prompts. Preserve the repaired product behavior and frozen engineering requirements.

## What a first-time visitor should understand

A judge with no medical or engineering background opens Priya's case. Within five seconds they should be able to say whose record this is, what needs attention, what to do next and whether anything has been shared. After review they should know exactly what Pharmacy can see and what stays private. A clinician must still be able to verify the original evidence quickly.

The old interface felt like a document stuffed into three columns. Two header rows showed server details, the dated notes appeared several times, a long medical report dominated the screen, and an empty sharing panel occupied a third of the width. Replace this structure. A change of colors and border radii alone fails the brief.

## Start with the real product and Impeccable

1. Read AGENTS.md, PHASES.md, PHASE-1-REPAIR-STATUS.md, PRODUCT.md and the frozen review and disclosure rules. Review the existing DESIGN.md as a record of the previous UI. Inspect web/src/app/page.tsx, web/src/components/workspace/, web/src/lib/, web/tests/e2e/phase1.spec.ts and docs/repair-screenshots/. Get a baseline view of the current desktop and phone experience.
2. Use the installed **Impeccable** skill at .agents/skills/impeccable/SKILL.md. Read it, run its context launcher once from the project root, and follow its replacement-design workflow in Operate mode. Read the local new-work, new-work-world and operate references and follow the concept selection process. Use this brief for the audience, tasks and constraints. Read craft-floor before UI edits. Use clarify for copy, adapt for responsive behavior and animate for transitions. Work through critique, audit, fixes, polish and document on the actual rendered result. Use the installed playbooks and supported tools. Report what you actually ran and what changed.
3. Keep the next agent's work focused on the interface. Use local synthetic fixtures only. No provider calls, new accounts, credits, cloud changes, PHI, analytics or external font dependencies. Use existing isolated test workflows. Keep the frozen design, evaluation cases, checksum files, prior reports and historical screenshots intact.

## Design the experience around one decision at a time

Aim for a polished, approachable healthcare app. Give the screen a clear focal point, generous breathing room, a confident type scale, purposeful color, recognizable icons with text, and a few distinct cards with different jobs. Establish a visual identity that carries across all three roles. Avoid a wall of identical tiles, nested boxes, decorative charts, stock imagery, hero marketing copy or a mandatory tutorial. Open directly into the authorized workspace.

**Clinical first view.** Use one compact header with ChartLock, current role, an honest demo label and access to activity. Keep the fixture role switch easy to find and label it “View demo as”. Put “Restart demo” behind a secondary menu and confirmation for authorized fixture users only. Give the patient a clear identity block using authorized details, a readable date and one concise reference. Keep “Demo · Fictional patient” visible and disclose sample results in fixture mode. Move technical information into authorized details. Never show cookies, session tokens or secrets.

Use this as the content hierarchy for the example case. Derive wording and state from the authorized response. These are copy examples, never client-side fixture answers.

| Moment | What the visitor should see | Main action |
|---|---|---|
| Before checking | Priya Sharma · Two visit notes are ready to compare. Show the proposed medicine nearby. | Compare notes |
| Checking | “Checking both notes…” with unobtrusive feedback tied to real work | Prevent a second request |
| Difference found | “The notes disagree about a possible reaction.” One visit reports no known drug allergies. A later note mentions a rash after penicillin. The cause is unconfirmed. | Review what to share |
| Review | “What Pharmacy will see” with the exact proposed information and recipient. “The full visit notes stay private.” | Approve and share / Don’t share |
| Queued or uncertain | “Approved. Waiting for sharing to finish.” If delivery is uncertain, say “We’re checking whether Pharmacy received the update.” | Give the appropriate next step without repeating the write |
| Verified | “Shared with Pharmacy” with a receipt and time if available. This confirms delivery only. | View activity or check the Pharmacy demo |
| Rejected or changed | “You declined to share this update” or “The record changed. Review the latest version.” | Return to the case or review again when supported |

**Make the comparison memorable.** Put the two visit summaries on paired, dated cards with a visually clear relationship. For example, show “12 Apr 2026 · Clinic visit” and “2 Oct 2026 · Emergency visit”. Highlight the meaningful difference in a short line. Give each card a “Read original note” action that opens the authorized source at the highlighted passage. Preserve the complete verbatim text, version, source location and integrity details on demand. Keep full notes and sensitive narrative closed by default. Closing a note restores focus and position.

**Make privacy visible.** The distinctive interaction should be watching the two records lead to one small proposed update. When the reviewer opens the preview, reveal the exact proposed fields in a clear reading order beside the recipient. Explain in one line what stays private without repeating private text. Keep the exact canonical payload available for inspection before approval, with its original bytes unchanged. Preserve the server-bound review digest, version, audience, source checks, review permissions, rejection, stale-review recovery, double-submit protection and handoff action. Approval authorizes sharing only. Never imply that the reaction is confirmed or medication is safe. If an older version is already shared, reflect that separately from the new draft.

**Pharmacy.** Lead with the proposed medicine and “Check shared history”. Distinguish no shared information yet, checking, unavailable evidence, restricted access, no match and human review needed. Explain each result in one sentence and expose supporting rule and receipt details on demand. Keep the fresh-session check and the real access-denial demonstration. Never reveal private notes or imply clearance.

**Billing.** Lead with the claim, its status and missing administrative information. Keep the real restricted-note request under “Check access”. On denial show “Billing can view the claim. Clinical notes are private.” Preserve the actual receipt. A policy denial should feel like the system working. Keep clinical data out of this screen and its network responses.

**Activity.** Replace the default technical table with a readable, time-ordered history. Each entry should explain who did what and the outcome, using only authorized events. Put permitted technical references behind “Details”. Distinguish application events from real provider evidence. Keep missing traces visibly unverified. Preserve the one-account application enforcement disclosure in demo details.

## Interaction quality

- Give each state one dominant next action. Keep secondary actions easy to find. Preserve role switching, manual review, source access, handoff, audit and every existing working path. Clear previous-role content immediately on session changes, including open drawers and late responses. No unauthorized data hidden with CSS or embedded in static UI code.
- Use short everyday sentences. Replace “Extract conflicting evidence”, “Disclosure preview”, “Approve & queue publication” and “published_verified” with the task language above. Keep exact medical source wording available. Use everyday dates and avoid raw enums, hashes, model names, document IDs and JSON on the overview. Never fabricate progress, elapsed times, proof or personas.
- Add restrained motion with a purpose. Examples include 150–250 ms transitions for the comparison reveal, a source drawer that opens from the selected card, and a quiet status change on verified delivery. Respect reduced motion. No looping decoration, confetti or timers that simulate backend success.
- At desktop widths, use space for the comparison and the active task. Show the review panel when there is something to review. At tablet widths, reflow before either card gets cramped. On phones, use one ordered column, compact summaries and a full-screen source or review sheet as appropriate. Keep the main action reachable without scrolling through full notes. Any sticky controls must clear content, keyboard and safe areas.
- Design for keyboard and touch. Include visible focus, logical focus return, accessible names, live status announcements, text alongside color, sufficient contrast, comfortable touch targets around 44 px and usable 200% zoom. Handle slow responses, empty data, long values, errors, denied access and reconnects.

## Prove it before finishing

1. Update role-based Playwright locators and copy assertions to match the new UX. Preserve behavioral assertions for canonical content, stale approval, rejection, worker failure, pending versus verified delivery, fresh pharmacy review, billing access, session separation and private-marker exclusion. Never keep visible technical strings solely to satisfy old tests. Add coverage for opening and closing sources, privacy preview, keyboard navigation, role switching with a drawer open and a full mobile approval journey.
2. Run the repaired isolated harness `./scripts/test-local.sh --browser` and the frozen checksum check `shasum -a 256 -c design-v1.0.sha256`. Run frontend typecheck, lint and production build if the harness doesn't cover them. Keep new screenshots in docs/ui-redesign/ and redirect test captures away from historical evidence. Record real results and blockers. Do not rewrite the prior repair fingerprint to hide changes.
3. Inspect actual browser renders at 1440×900, 1280×720, 1024×768, 768×1024, 390×844 and 360×800. Save first-viewport screenshots alongside full-page views. Capture before and after clinical desktop and phone views, comparison, original note, review, pending, verified, Pharmacy, Billing denial and activity. Check alignment, hierarchy, clipping, layout shifts, focus, safe areas and horizontal overflow. A passing width assertion alone is insufficient.
4. Review the first screenshot with no narration. Can someone point to the person, task, sharing status and next action? Can they tell which information stays private before approving? If the answer depends on knowing medical or developer terminology, revise the design. Report this as a self-review unless actual people participated.
5. Fix the issues surfaced by visual inspection and repeat the affected checks. Replace DESIGN.md with the implemented visual system using Impeccable document. Update outdated UI guidance in PRODUCT.md where necessary. Write PRE-PHASE-2-UI-STATUS.md with the main changes, screenshots, concrete critique findings and fixes, test results, reproduction instructions and any remaining limitations. Include the new design guidance for Phase 2.

Finish with links to the best desktop and phone screenshots and tell me how to open the local demo. Do not implement corrections, P-102 or new cloud features in this pass.
