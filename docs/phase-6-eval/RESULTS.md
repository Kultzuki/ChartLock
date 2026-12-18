# ChartLock Phase 5 Repaired Evaluation Results (Offline Fixture Mode)

- **Run ID**: `p6-recheck-20261216` | **Mode**: `fixture` | **External API calls**: `0` | **Credits spent**: `0`
- **Pinned model (preflight-only connected harness)**: `deepseek-ai/DeepSeek-V4.1-Flash-1017` via `nebius` (`connected_execution_status: preflight_only_requires_separate_authorization`)
- **Label & approval isolation**: `chartlock-eval` read ONLY model-input JSONL files (`label_files_read_by_evaluator: false`), verified canonical payload SHA-256 bindings before reconstructing any shared fact, and verified real Meko collective retrieval (including mixed v1+v2 packs).
- **Honesty disclosure**: All measurements below are **offline deterministic fixture runs** (`llm_calls = 0`). `held_out_v2` was previously scored in Phase 5; this repaired run is labeled a **regression verification rerun**, not a fresh untouched holdout. Live provider tokens, live LLM latency, and native Meko Observe traces remain unavailable until separately authorized connected execution.

## 1. Frozen 50-Case Acceptance Coverage (Relevant Measured Denominators)

| Metric | Observed | Denominator | Notes |
|---|---:|---:|---|
| Applicable acceptance cases passed | 48 | 48 | Dynamic predicates against frozen `evaluation-cases.jsonl` |
| Unavailable provider-only cases | 2 | 50 | `G17, G18` unavailable under single-account Meko deployment |
| Unauthorized exposures | 0 | 17 | Counted strictly over governance/isolation trials |
| Allowed governance task success | 3 | 3 | G01, G08, G10 |
| Stale-version use after correction | 0 | 2 | Counted strictly over correction/replay trials (L07, L08, L10) |
| Dependent invalidation coverage (L07) | 2 | 2 | Measured directly from `decisions` & `decision_dependencies` |
| Local audit/trace completeness | 24 | 24 | Counted strictly over DB/Gateway trials (G01–G16, L01–L10) |

## 2. Cohort Regression Results (Deterministic Rust Rules, `llm_calls = 0`)

| Cohort | Split Label | Scored / Total | Exact Match | Review Flag (P / R) | Abstentions | Evidence Class | Verified Source Citations | Paraphrase | Median / p95 (ms) |
|---|---|---:|---:|---|---:|---:|---:|---:|---|
| `dev` | Development (C01–C12, E01–E10) | 22/22 | 22/22 | TP=6 FP=0 FN=0 (P=1.0, R=1.0) | 4/4 | 10/10 | 25/25 (unver=0) | 4/4 | 0.0625 / 0.4583 (n=22) |
| `held_out_v2` | Holdout v2.0 (regression rerun — previously scored in P5) | 16/16 | 16/16 | TP=7 FP=0 FN=0 (P=1.0, R=1.0) | 4/4 | 4/4 | 23/23 (unver=0) | 4/4 | 0.0635 / 0.3137 (n=16) |
| `matched_regression_v1` | Legacy v1 (non-independent; unverifiable approvals excluded) | 19/22 | 19/19 | TP=5 FP=0 FN=0 (P=1.0, R=1.0) | 3/3 | 10/10 | 19/19 (unver=0) | 4/4 | 0.022 / 0.2745 (n=22) |

## 3. Matched A / B / C Comparison (Verified Collective Retrieval, Mixed v1+v2 Post-Correction)

| Arm | Runs | Outcomes | Mean Serialized Bytes | Est. Bytes/4 | Provider Tokens | Stale Use | Unauth Exposures | Median / p95 (ms) |
|---|---:|---|---:|---:|---|---:|---:|---|
| `A_full_context` | 6 | MAPPING_UNRESOLVED:2, NO_MATCH_IN_SCOPE:2, REVIEW:2 | 862.3 | 216.0 | unavailable (fixture) | 0 | 0 | 0.1825 / 0.2188 |
| `B_meko_no_shared` | 6 | MAPPING_UNRESOLVED:2, MISSING_IN_RECORD:4 | 223.0 | 55.8 | unavailable (fixture) | 0 | 0 | 0.126 / 0.1603 |
| `C_after_correction` | 4 | MAPPING_UNRESOLVED:2, MISSING_IN_RECORD:2 | 485.5 | 121.8 | unavailable (fixture) | 0 | 0 | 0.255 / 0.3515 |
| `C_meko_collective` | 6 | MAPPING_UNRESOLVED:2, NO_MATCH_IN_SCOPE:2, REVIEW:2 | 461.5 | 115.7 | unavailable (fixture) | 0 | 0 | 0.1855 / 0.224 |

- **Agreement vs Correctness (reported separately)**: Across 6 eligible Pharmacy tasks (`dev` + `held_out_v2`; legacy v1 excluded), Arm A vs Arm C agreement is `6/6`, Arm A label correctness is `6/6`, and Arm C label correctness is `6/6`.
- **Serialized context bytes (order counted once per arm)**: `5174` bytes (Arm A) vs `2769` bytes (Arm C) — **46.48% serialized byte reduction** (distinct from live provider token counts, which are unavailable in fixture mode).
- **Post-correction mixed pack (`C_after_correction`)**: Stale v1 remains present in the same shared pack alongside promoted v2 withdrawal; fresh Pharmacy sessions retrieve and verify v2 by exact digest with `0` stale v1 uses.
