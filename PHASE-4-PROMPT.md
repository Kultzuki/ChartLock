# Phase 4 · Synthetic dataset and evidence quality

Implement and verify Phase 4 in this workspace. Stop before Phase 5. Follow AGENTS.md and use this compact handoff. No bulk context load.

**Start here.** The original Phase 3 suite passed, but five extra review tests failed. If PHASE-3-REPAIR-STATUS.md exists, read its first 12 lines and check that all five permanent tests pass. If repairs are incomplete, read PHASE-3-FIXES.md, implement and test them first, and write the repair status. In this combined chat continue directly to Phase 4 once green. Keep earlier screenshots, private configuration and the developer database intact.

**Load on demand.** For the dataset use only ChartLock-design-review.md §§6–7 and the C/E rows of evaluation-cases.jsonl initially. Locate functions with rg. Skip prior reports, full files and long logs. Read additional excerpts only as needed. Summarize command results and inspect failures selectively.

```sh
shasum -a 256 -c design-v1.0.sha256
sed -n '164,192p' ChartLock-design-review.md
rg '"id":"[CE][0-9]{2}"' evaluation-cases.jsonl
```

**Working state.** Preserve P-101 corrections, P-102 family-only control, versioned evidence, role isolation, comparison, timeline and replay. Stay in CHARTLOCK_MODE=fixture. Use local synthetic sources and isolated SQL tests. Keep the single-account Meko gateway and separate approved publisher. G17/G18 remain unavailable. No cloud calls, credentials, pack changes or credits in this chat. Public reference verification is fine. Nebius Token Factory is the selected connected adapter. The earlier diagnostic only validated one P-101 extraction. Test its contract offline using synthetic JSON. No provider switch.

**Goal** — Replace assumptions that only work for the two demo charts with reproducible synthetic inputs and evidence handling that works on unseen cases. Keep the development and held-out sets separate.

## Work

1. Build an offline Python pipeline using Synthea FHIR R4. Pin version, seed, reference date and export settings. Record source hashes, scenario IDs and deterministic overlays. Include a tiny local synthetic sample and reproducible generation and validation commands. If Synthea cannot run, label any hand-authored fixtures accurately and leave its integration pending. No real patient records or imports.
2. Normalize the needed encounters, observations, medication orders, reported use and reaction evidence. Distinguish event time from when the information became known. Check units, status, negation, family history, duplicates, conflicting medication statements, uncertainty and future results. Avoid whole-chart ingestion into every role. Keep expected labels in an isolated scoring location.
3. Build positive and negative pairs from the frozen C and E scenarios. Split by base patient and scenario family before paraphrasing. Check overlap, contradictions introduced by unrelated generated facts and leakage into prompts or source filenames. Keep the held-out cohort sealed for Phase 5. The published acceptance cases are development checks.
4. Implement optional Adaption Labs integration behind an explicit flag. Use Invent for free-form templates and Create plus Adapt for controlled prompt rephrasing. Estimate first, use a separate pilot dataset, preserve IDs and intentional pairs, and compare subject, dates, drugs, negation and uncertainty against the input. Quarantine ambiguous samples for review. Keep an offline alternative. The historical 1,000 credits are a ceiling subject to remaining balance and authorization. Never generate truth labels or prescribing rules from AI output.
5. In crates/chartlock-core/src/validator.rs and chartlock-gateway/src/lib.rs, distinguish invalid model output from an evidence-backed family-only finding. InvalidSubject currently fires before document validation. Test unknown subjects, unsupported quotes and family evidence separately. Remove fixed P-101 sentence and answer assumptions in the general extraction path, including Nebius prompt examples. Validate abstentions and unseen cases without relying on patient IDs, scenario labels or exact demo sentences. Pin the prompt version. Extend the existing Rust evidence rules and citation checks for the defined examples only. Use reviewed primary references from the design, verify the relevant source passages, record revision and hashes and distinguish demo freshness policy from label requirements. Flag uncertainty for a person. No medication recommendations. Validate authorized spans, attribution and chronology before exposing generated claims. Distinguish no qualifying evidence, invalid or stale evidence, conflict, restricted access and source failure.
6. Exercise these states in the existing workspace with clear explanations and evidence links. For UI work use the installed Impeccable skill and current design tokens. Preserve plain-language cards, source drawers, keyboard interaction and phone layouts. Keep the evaluation cohort offline by default. Provide a manifest and optional bounded seeding plan that cannot overwrite existing demo packs.

## Exit evidence

Run C01–C12 and E01–E10 individually against real code, plus prior regressions. Keep expected outputs in the scorer. Run fmt, Clippy, Python pipeline tests, `./scripts/test-local.sh --browser` and the frozen checksums. Route new screenshots to docs/phase-4/ first. Inspect desktop, tablet and phone results. Demonstrate deterministic rebuild or explain any nondeterminism with pinned exported inputs. Show one case where a strong document match cannot supply a missing result, and another where a valid structured result survives a weak text match. Report accepted, excluded and quarantined counts, data provenance, actual credit usage and known gaps. Start PHASE-4-STATUS.md with a maximum 12-line summary, then include case outcomes, dataset and split identifiers, commands and how PHASE-5-PROMPT.md can run the held-out evaluation without leakage.
