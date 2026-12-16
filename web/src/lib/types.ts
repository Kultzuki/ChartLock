export type Role = "clinical" | "pharmacy" | "billing";
export type RuntimeMode = "fixture" | "integration" | "live";

export interface AuthenticatedPrincipal {
  session_id: string;
  principal_id: string;
  username: string;
  display_name: string;
  role: Role;
  can_approve_disclosure: boolean;
}

export interface HealthStatus {
  status: string;
  mode: RuntimeMode;
  llm_provider: string;
  llm_model: string;
  gemini_configured: boolean;
  meko_configured: boolean;
  p101_packs_configured: number;
  quota?: {
    meko_calls_total: number;
    gemini_calls_total: number;
    gemini_input_tokens: number;
    gemini_output_tokens: number;
  };
}

export interface ClinicalDocument {
  document_id: string;
  patient_id: string;
  version: number;
  doc_type: string;
  title: string;
  observed_on: string;
  content: string;
  content_sha256: string;
  private_marker_present: boolean;
}

export interface ProposedMedicationOrder {
  order_id: string;
  patient_id: string;
  drug_name: string;
  dose: string;
  status: string;
  effective_at: string;
}

export interface ShareableFactPayload {
  fact_id: string;
  version: number;
  patient_id: string;
  kind: string;
  substance: string;
  manifestation: string;
  verification: string;
  observed_on: string;
  receipt: string;
}

export interface FactVersionRecord {
  review: {
    run_id: string;
    digest: string;
    canonical: string;
    audience: string;
    destination: string;
    comparison_sha256: string;
    policy: string;
    supersedes_version?: number | null;
    supersedes_digest?: string | null;
  };
  fact_id: string;
  version: number;
  patient_id: string;
  kind: string;
  substance: string;
  manifestation: string;
  verification: string;
  observed_on: string;
  receipt: string;
  status: string;
  supersedes_version?: number | null;
  is_withdrawal?: boolean;
  correction_reason?: string | null;
  correction_signer?: string | null;
  correction_signed_at?: string | null;
  source_doc_id: string;
  source_doc_version: number;
  source_doc_sha256: string;
  source_quote: string;
  source_offset_start: number;
  source_offset_end: number;
  comparison_doc_id: string;
  comparison_doc_version: number;
  comparison_quote: string;
  approved_payload_json: ShareableFactPayload;
  approved_payload_sha256: string;
  extraction_provider: string;
  extraction_model: string;
  updated_at: string;
}

export interface OutboxJob {
  outbox_id: string;
  publication_id: string;
  fact_id: string;
  fact_version: number;
  patient_id: string;
  destination_pack_domain: string;
  approved_payload_sha256: string;
  state: string;
  attempt_count: number;
  max_attempts: number;
  meko_conversation_id: string | null;
  remote_memory_id: string | null;
  add_to_promote_ms: number | null;
  promote_to_visible_ms: number | null;
  last_error: string | null;
}

export interface DecisionRecord {
  decision_id: string;
  patient_id: string;
  role: string;
  order_id: string | null;
  rule_id: string;
  rule_version: string;
  outcome: string;
  fact_id: string | null;
  fact_version: number | null;
  fact_digest: string | null;
  receipt_json: Record<string, unknown>;
  status: string;
  meko_trace_ref: string | null;
  artifact_sha256: string | null;
  created_at: string;
  mode?: string;
  publication_id?: string | null;
  evidence_snapshot_json?: Record<string, unknown>;
  outdated_at?: string | null;
  outdated_reason?: string | null;
  outdated_by_fact_id?: string | null;
  outdated_by_fact_version?: number | null;
  superseded_by_decision_id?: string | null;
  artifact_filename?: string | null;
  artifact_content_hash?: string | null;
}

export interface WhatChangedRow {
  item_key: string;
  label: string;
  before_status: string;
  after_status: string;
  state_tone: "withdrawn" | "outdated" | "updated" | "unchanged" | "preserved" | "pending" | string;
  detail: string;
  decision_id: string | null;
  replayable: boolean;
}

export interface WhatChangedSummary {
  has_correction: boolean;
  addendum_loaded: boolean;
  correction_state: string;
  next_actor: string;
  next_action_summary: string;
  safety_notice: string;
  original_fact_version: number | null;
  correction_fact_version: number | null;
  rows: WhatChangedRow[];
}

export interface HistoricalSourceRef {
  document_id: string;
  version: number;
  title: string;
  observed_on: string;
  content_sha256: string;
  verified_hash_match: boolean;
}

export interface DecisionDependencyRecord {
  decision_id: string;
  depends_on_fact_id: string | null;
  depends_on_fact_version: number | null;
  depends_on_publication_id: string | null;
  depends_on_decision_id: string | null;
  dependency_kind: string;
  created_at: string;
}

export interface HistoricalReplayView {
  decision_id: string;
  patient_id: string;
  role: string;
  status: string;
  is_historical: boolean;
  verified_integrity: boolean;
  live_inference_used: boolean;
  fresh_retrieval_used: boolean;
  created_at: string;
  order_id: string | null;
  rule_id: string;
  rule_version: string;
  outcome: string;
  fact_id: string | null;
  fact_version: number | null;
  fact_digest: string | null;
  publication_id: string | null;
  approved_by: string | null;
  approved_at: string | null;
  approval_policy_version: string | null;
  artifact_sha256: string | null;
  artifact_filename: string | null;
  outdated_at: string | null;
  outdated_reason: string | null;
  outdated_by_fact_id: string | null;
  outdated_by_fact_version: number | null;
  superseded_by_decision_id: string | null;
  dependencies: DecisionDependencyRecord[];
  evidence_snapshot: Record<string, unknown>;
  source_documents: HistoricalSourceRef[];
}

export interface BillingWorkspaceView {
  patient_id: string;
  patient_name: string;
  claim: BillingClaim;
  latest_decision: DecisionRecord | null;
  unaffected_by_clinical_correction: boolean;
}

export interface ClinicalWorkspaceView {
  patient_id: string;
  patient_name: string;
  dob: string;
  mrn: string;
  synthetic_banner: string;
  mode: RuntimeMode;
  documents: ClinicalDocument[];
  proposed_order: ProposedMedicationOrder | null;
  latest_fact: FactVersionRecord | null;
  fact_versions: FactVersionRecord[];
  outbox: OutboxJob | null;
  recent_decisions: DecisionRecord[];
  addendum_loaded: boolean;
  current_pharmacy_decision: DecisionRecord | null;
  current_handoff: DecisionRecord | null;
  what_changed: WhatChangedSummary;
}

export interface MedicationRuleEvaluation {
  rule_id: string;
  rule_version: string;
  order_id: string;
  drug_name: string;
  mapped_ingredient: string | null;
  mapped_class: string | null;
  outcome:
    | "history_unresolved"
    | "review_required"
    | "source_unavailable"
    | "access_restricted"
    | "verification_pending"
    | "no_match_in_scope";
  fact_id: string | null;
  fact_version: number | null;
  fact_digest: string | null;
  fact_verification: string | null;
  opaque_receipt: string | null;
  reference_citation: string;
  explanation: string;
  human_review_required: boolean;
  prescribing_or_clearance_issued: boolean;
}

export interface PharmacyWorkspaceView {
  patient_id: string;
  patient_name: string;
  synthetic_banner: string;
  mode: RuntimeMode;
  proposed_order: ProposedMedicationOrder | null;
  latest_evaluation: MedicationRuleEvaluation | null;
  latest_decision: DecisionRecord | null;
  update_pending: boolean;
  pending_publication_id: string | null;
  meko_trace_ref: string | null;
  recent_decisions: DecisionRecord[];
}

export interface BillingClaim {
  claim_id: string;
  patient_id: string;
  encounter_date: string;
  claim_status: string;
  missing_admin_fields: string[];
  administrative_note: string;
}

export interface PolicyDenialReceipt {
  denial_id: string;
  patient_id: string;
  actor_role: Role;
  requested_action: string;
  reason: string;
  enforcement_layer: string;

  timestamp: string;
}

export interface AuditEventView {
  event_id: string;
  actor_principal_id: string;
  actor_role: string;
  agent_name: string;
  action: string;
  patient_id: string;
  pack_domain: string | null;
  purpose: string;
  result: string;
  sanitized_summary: string;
  meko_conversation_id: string | null;
  latency_ms: number | null;
  created_at: string;
}

export interface ProgressEvent {
  run_id: string | null;
  publication_id: string | null;
  patient_id: string;
  stage: string;
  status: string;
  timestamp: string;
}
