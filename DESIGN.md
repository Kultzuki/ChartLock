# ChartLock Design System

Updated via Impeccable (Operate mode) from the Warm Clinical Pre-Phase 2 Care Workspace. Supersedes the earlier three-column layout and dark-teal shell.

## Aesthetic Direction & Mode
- **Surface Mode:** Operate — a calm, serious, Linear + Stripe + modern healthcare clinical workspace ("Warm Clinical Privacy Boundary Workspace") designed for eight-hour-a-day clinical readability and immediate five-second comprehension.
- **Core Visual Idea:** A quiet, low-profile warm-white top bar over a warm neutral alabaster canvas (`#F7F7F2`), accented with restrained botanical pine/sage (`#34594D`, `#668B76`, `#E8EFE8`), crisp `1px` hairline borders, `10–12px` radii, and a chronological visit timeline converging into one inspectable shared summary.
- **Anti-Patterns Refused:** No heavy dark navigation bars competing with clinical content, no dense three-column document walls, no generic KPI tile grids, no glassmorphism, no purple/blue gradients, no eyebrow kickers, and no one-sided colored border bars on rounded boxes.

## Color Tokens (`web/src/app/globals.css`)
- **Warm Neutral Surfaces:**
  - App Canvas (`--bg-canvas`): `#F7F7F2` (warm clinical alabaster)
  - Card & Header Surface (`--bg-surface`): `#FFFFFF` with subtle `1px` border and restrained shadow (`0 1px 2px rgba(40, 53, 47, 0.04)`)
  - Soft Sage Accent Wash (`--bg-sage-soft` / `--bg-sage-wash`): `#E8EFE8` / `#F2F6F2`
  - Neutral Stone Well (`--bg-stone`): `#F1F2EC`
- **Borders:** `--border-subtle: #E3E5DF`, `--border-strong: #CBD0C6`, `--border-sage: #CDDDCF`
- **Typography Ink:** `--ink-primary: #28352F`, `--ink-secondary: #53625A`, `--ink-muted: #6E7D75`
- **Primary Accent (Warm Botanical Pine / Sage):** `--accent-primary: #34594D`, `--accent-primary-hover: #27453B`, `--accent-secondary: #668B76`
- **Semantic Clinical States (WCAG AA, restrained):**
  - Unconfirmed Reaction / Review Required / Missing Admin Info (Warm Amber): `#9A5B13` ink on `#FDF8EC` surface with `#ECD49E` border
  - Shared Verified / Allowed Claim / Policy Working (Forest Emerald): `#1F6E4A` ink on `#EDF7F1` surface with `#B9DFC8` border
  - Declined / Delivery Paused / Error (Restrained Crimson): `#A63232` ink on `#FDF2F2` surface with `#F0C4C4` border

## Typography & Spacing (`web/src/app/layout.tsx`)
All typefaces are self-hosted locally in `web/src/app/fonts/` with zero external network fetches:
- **UI Sans:** `Plus Jakarta Sans` (`--font-sans`) on a functional fixed scale (`26–28px` patient name, `17–18px` task/card headings, `15–16px` body/clinical observations, `13–14px` supporting copy, `12px` metadata).
- **Verbatim Clinical Source Prose:** `Newsreader` (`--font-serif`, `.font-clinical`) at `16px` / `1.75` line-height (`max-w-[62ch]`) exclusively inside the on-demand `SourceNoteDrawer`.
- **Technical Metadata:** `JetBrains Mono` (`--font-mono`, `.font-mono-data`, `tabular-nums`) tucked inside progressive-disclosure `<details>` blocks for canonical JSON, IDs, receipts, and SHA-256 digests.
- **Spacing & Radii:** `8px` base rhythm, `20px` card padding, `12px` (`rounded-xl`) card radius, `10px` (`rounded-[10px]`) button radius, subtle borders over heavy shadows.

## Layout, Navigation & Components
- **Low-Profile Light Header (`ChartHeader.tsx`):** Single compact row on desktop (`lg:sticky lg:top-0`), clean 2-row layout on mobile/tablet. Separates ChartLock mark, doctor identity, `View demo as` segmented control (`Clinical`, `Pharmacy`, `Billing`), `Activity` button, and `Demo options` menu (`Demo details & policy`, authorized `Restart demo` confirmation dialog).
- **Structured Patient Header:** Consistent across Clinical, Pharmacy, and Billing with a restrained soft-sage initials badge (`PS`), prominent patient name (`Priya Sharma`), quiet single-line demographics/demo notice, and right-aligned sharing status badge.
- **Clinical Workspace (`ClinicalWorkspace.tsx`):** Centered `max-w-[1000px]` flow:
  1. Compact **Active Decision Focus Card** with icon, clear heading, one-line explanation, and single dominant `#34594D` action.
  2. Compact **Proposed Medicine** strip.
  3. **Chronological Visit History** with a connected timeline rail (`12 Apr 2026` → `2 Oct 2026`) and compact paired cards separating clinical observation quotes from metadata (`Private notes sealed`) and `Read original note` triggers.
  4. **Signature Privacy Boundary Card** (`What Pharmacy will see` / `What was shared with Pharmacy` beside `The full visit notes stay private.`) with collapsible `Inspect exact shared data` (`data-testid="canonical"`).
  5. **Clinical Handoff Card** after verified sharing.
- **Pharmacy (`PharmacyReviewPanel.tsx`), Billing (`BillingAccessPanel.tsx`), and Drawers (`SourceNoteDrawer.tsx`, `ActivityDrawer.tsx`):** Share the exact Warm Clinical tokens, patient header, compact card geometry, plain-language states, collapsible receipts, `Escape` focus return, and immediate drawer teardown on role switch.

## Motion, Responsive Breakpoints & Accessibility
- **Motion:** Restrained `160–200ms` `cubic-bezier(0.16, 1, 0.3, 1)` transitions; under `prefers-reduced-motion: reduce`, keyframe animations are disabled (`animation: none !important`) for instantaneous full-opacity rendering.
- **Verified Viewports:** `1440×900`, `1280×720`, `1024×768`, `768×1024`, `390×844`, and `360×800` with zero horizontal overflow (`scrollWidth <= innerWidth`), `viewport-fit=cover`, and full keyboard operability.
