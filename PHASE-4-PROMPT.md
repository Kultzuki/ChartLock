# Phase 4 · Synthetic dataset and evidence quality

Implement this phase in ChartLock. Read PHASES.md and follow its shared instructions, including the solo-account policy, UI review, verification and handoff. Start from PHASE-3-STATUS.md. Keep the two live demonstration patients stable.

**Goal** — Replace assumptions that only work for the two demo charts with reproducible synthetic inputs and evidence handling that works on unseen cases. Keep the development and held-out sets separate.

## Work

1. Build an offline Python pipeline using Synthea FHIR R4. Pin version, seed, reference date and export settings. Record source hashes, scenario IDs and deterministic overlays. Include a tiny local synthetic sample and reproducible generation and validation commands. If Synthea cannot run, label any hand-authored fixtures accurately and leave its integration pending. No real patient records or imports.
2. Normalize the needed encounters, observations, medication orders, reported use and reaction evidence. Distinguish event time from when the information became known. Check units, status, negation, family history, duplicates, conflicting medication statements, uncertainty and future results. Avoid whole-chart ingestion into every role. Keep expected labels in an isolated scoring location.
3. Build positive and negative pairs from the frozen C and E scenarios. Split by base patient and scenario family before paraphrasing. Check overlap, contradictions introduced by unrelated generated facts and leakage into prompts or source filenames. Keep the held-out cohort sealed for Phase 5. The published acceptance cases are development checks.
4. Implement optional Adaption Labs integration behind an explicit flag. Use Invent for free-form templates and Create plus Adapt for controlled prompt rephrasing. Estimate first, use a separate pilot dataset, preserve IDs and intentional pairs, and compare subject, dates, drugs, negation and uncertainty against the input. Quarantine ambiguous samples for review. Keep an offline alternative. The historical 1,000 credits are a ceiling subject to remaining balance and authorization. Never generate truth labels or prescribing rules from AI output.
5. Extend the existing Rust evidence rules and citation checks for the defined examples only. Use reviewed primary references from the design, verify the relevant source passages, record revision and hashes and distinguish demo freshness policy from label requirements. Flag uncertainty for a person. No medication recommendations. Validate authorized spans, attribution and chronology before exposing generated claims. Distinguish no qualifying evidence, invalid or stale evidence, conflict, restricted access and source failure.
6. Exercise these states in the existing workspace with clear explanations and evidence links. Use Impeccable for UI changes. Keep the evaluation cohort offline by default. Provide a manifest and optional bounded seeding plan that cannot overwrite existing demo packs.

## Exit evidence

Run C01–C12 and E01–E10 plus prior regressions. Demonstrate deterministic rebuild or explain any nondeterminism with pinned exported inputs. Show one case where a strong document match cannot supply a missing result, and another where a valid structured result survives a weak text match. Report accepted, excluded and quarantined counts, data provenance, actual credit usage and known gaps. Write PHASE-4-STATUS.md with dataset and split identifiers, commands and how PHASE-5-PROMPT.md can run the held-out evaluation without leakage.
