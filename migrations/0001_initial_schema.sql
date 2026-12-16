-- ChartLock Phase 1 Schema & Row-Level Security
-- Executed by migration owner role (chartlock_admin).
-- Application processes connect as non-owner roles chartlock_app and chartlock_publisher (NOBYPASSRLS).

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'chartlock_app') THEN
        CREATE ROLE chartlock_app LOGIN PASSWORD 'chartlock_app_local_pw'
            NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'chartlock_publisher') THEN
        CREATE ROLE chartlock_publisher LOGIN PASSWORD 'chartlock_pub_local_pw'
            NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS;
    END IF;
END
$$;

-- 1. Principals & Server-Authenticated Sessions
CREATE TABLE IF NOT EXISTS principals (
    principal_id TEXT PRIMARY KEY,
    username TEXT NOT NULL UNIQUE,
    display_name TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('clinical', 'pharmacy', 'billing')),
    can_approve_disclosure BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS sessions (
    session_id UUID PRIMARY KEY,
    principal_id TEXT NOT NULL REFERENCES principals(principal_id),
    token_hash TEXT NOT NULL UNIQUE,
    role TEXT NOT NULL CHECK (role IN ('clinical', 'pharmacy', 'billing')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_sessions_token_hash ON sessions(token_hash);

-- 2. Assignments & Fixed Datapack Bindings
CREATE TABLE IF NOT EXISTS assignments (
    assignment_id UUID PRIMARY KEY,
    principal_id TEXT NOT NULL REFERENCES principals(principal_id),
    role TEXT NOT NULL CHECK (role IN ('clinical', 'pharmacy', 'billing')),
    patient_id TEXT NOT NULL,
    purpose TEXT NOT NULL,
    valid_from TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    valid_until TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_assignments_lookup
    ON assignments(principal_id, patient_id, role);

CREATE TABLE IF NOT EXISTS pack_bindings (
    patient_id TEXT NOT NULL,
    domain TEXT NOT NULL CHECK (domain IN ('clinical', 'pharmacy', 'billing', 'shared_care')),
    pack_uuid TEXT NOT NULL,
    mode TEXT NOT NULL CHECK (mode IN ('fixture', 'integration', 'live')),
    conversation_search_opt_out BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (patient_id, domain, mode)
);

-- 3. Clinical Documents, Observations, Medication Events & Billing Claims
CREATE TABLE IF NOT EXISTS clinical_documents (
    document_id TEXT NOT NULL,
    patient_id TEXT NOT NULL,
    version INTEGER NOT NULL,
    doc_type TEXT NOT NULL,
    title TEXT NOT NULL,
    observed_on DATE NOT NULL,
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    content TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    private_marker_present BOOLEAN NOT NULL DEFAULT FALSE,
    meko_document_key TEXT,
    PRIMARY KEY (document_id, version)
);

CREATE INDEX IF NOT EXISTS idx_clinical_documents_patient
    ON clinical_documents(patient_id, observed_on);

CREATE TABLE IF NOT EXISTS observations (
    observation_id TEXT PRIMARY KEY,
    patient_id TEXT NOT NULL,
    source_id TEXT NOT NULL,
    version INTEGER NOT NULL,
    code TEXT NOT NULL,
    value_text TEXT NOT NULL,
    unit TEXT,
    status TEXT NOT NULL,
    effective_at TIMESTAMPTZ NOT NULL,
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS medication_events (
    event_id TEXT PRIMARY KEY,
    patient_id TEXT NOT NULL,
    source_id TEXT NOT NULL,
    version INTEGER NOT NULL,
    event_kind TEXT NOT NULL CHECK (event_kind IN ('order', 'statement')),
    drug_name TEXT NOT NULL,
    dose TEXT NOT NULL,
    status TEXT NOT NULL,
    effective_at TIMESTAMPTZ NOT NULL,
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS billing_claims (
    claim_id TEXT PRIMARY KEY,
    patient_id TEXT NOT NULL,
    encounter_date DATE NOT NULL,
    claim_status TEXT NOT NULL,
    missing_admin_fields JSONB NOT NULL DEFAULT '[]'::jsonb,
    administrative_note TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 4. Workflow Runs, Fact Versions, Approvals & Publication Outbox
CREATE TABLE IF NOT EXISTS workflow_runs (
    run_id UUID PRIMARY KEY,
    patient_id TEXT NOT NULL,
    principal_id TEXT NOT NULL REFERENCES principals(principal_id),
    role TEXT NOT NULL CHECK (role IN ('clinical', 'pharmacy', 'billing')),
    mode TEXT NOT NULL CHECK (mode IN ('fixture', 'integration', 'live')),
    workflow_kind TEXT NOT NULL,
    state TEXT NOT NULL,
    started_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    completed_at TIMESTAMPTZ,
    error_code TEXT,
    meko_conversation_id TEXT
);

CREATE TABLE IF NOT EXISTS fact_versions (
    fact_id TEXT NOT NULL,
    version INTEGER NOT NULL,
    patient_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    substance TEXT NOT NULL,
    manifestation TEXT NOT NULL,
    verification TEXT NOT NULL,
    observed_on DATE NOT NULL,
    receipt TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN (
        'draft_extracted',
        'pending_review',
        'rejected',
        'approved_queued',
        'publishing',
        'ambiguous_reconciling',
        'published_verified',
        'verification_failed',
        'stale_source_changed',
        'superseded'
    )),
    supersedes_version INTEGER,
    source_doc_id TEXT NOT NULL,
    source_doc_version INTEGER NOT NULL,
    source_doc_sha256 TEXT NOT NULL,
    source_quote TEXT NOT NULL,
    source_offset_start INTEGER NOT NULL,
    source_offset_end INTEGER NOT NULL,
    comparison_doc_id TEXT NOT NULL,
    comparison_doc_version INTEGER NOT NULL,
    comparison_quote TEXT NOT NULL,
    approved_payload_json JSONB NOT NULL,
    approved_payload_sha256 TEXT NOT NULL,
    extraction_provider TEXT NOT NULL,
    extraction_model TEXT NOT NULL,
    created_by_run_id UUID REFERENCES workflow_runs(run_id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (fact_id, version)
);

CREATE TABLE IF NOT EXISTS approvals (
    approval_id UUID PRIMARY KEY,
    publication_id TEXT NOT NULL UNIQUE,
    fact_id TEXT NOT NULL,
    fact_version INTEGER NOT NULL,
    patient_id TEXT NOT NULL,
    actor_principal_id TEXT NOT NULL REFERENCES principals(principal_id),
    decision TEXT NOT NULL CHECK (decision IN ('approved', 'rejected')),
    reason TEXT,
    destination_domain TEXT NOT NULL,
    policy_version TEXT NOT NULL,
    expected_source_sha256 TEXT NOT NULL,
    approved_payload_sha256 TEXT NOT NULL,
    decided_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    FOREIGN KEY (fact_id, fact_version) REFERENCES fact_versions(fact_id, version)
);

CREATE TABLE IF NOT EXISTS publication_outbox (
    outbox_id UUID PRIMARY KEY,
    publication_id TEXT NOT NULL UNIQUE,
    fact_id TEXT NOT NULL,
    fact_version INTEGER NOT NULL,
    patient_id TEXT NOT NULL,
    destination_pack_domain TEXT NOT NULL CHECK (destination_pack_domain = 'shared_care'),
    approved_payload_json JSONB NOT NULL,
    approved_payload_sha256 TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN (
        'queued',
        'publishing',
        'ambiguous_reconciling',
        'published_verified',
        'failed_retryable',
        'failed_review_required'
    )),
    attempt_count INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 5,
    meko_conversation_id TEXT,
    remote_memory_id TEXT,
    promoted_at TIMESTAMPTZ,
    verified_at TIMESTAMPTZ,
    add_to_promote_ms BIGINT,
    promote_to_visible_ms BIGINT,
    last_error TEXT,
    locked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    FOREIGN KEY (fact_id, fact_version) REFERENCES fact_versions(fact_id, version)
);

CREATE INDEX IF NOT EXISTS idx_publication_outbox_state
    ON publication_outbox(state, updated_at);

-- 5. Decisions, Dependencies & Handoff Artifacts
CREATE TABLE IF NOT EXISTS decisions (
    decision_id UUID PRIMARY KEY,
    patient_id TEXT NOT NULL,
    run_id UUID REFERENCES workflow_runs(run_id),
    role TEXT NOT NULL CHECK (role IN ('clinical', 'pharmacy', 'billing')),
    order_id TEXT,
    rule_id TEXT NOT NULL,
    rule_version TEXT NOT NULL,
    outcome TEXT NOT NULL,
    fact_id TEXT,
    fact_version INTEGER,
    fact_digest TEXT,
    receipt_json JSONB NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('current', 'outdated')),
    meko_trace_ref TEXT,
    artifact_sha256 TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS decision_dependencies (
    decision_id UUID NOT NULL REFERENCES decisions(decision_id),
    depends_on_fact_id TEXT,
    depends_on_fact_version INTEGER,
    depends_on_decision_id UUID REFERENCES decisions(decision_id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 6. Append-Only Audit Events & API Quota Ledger
CREATE TABLE IF NOT EXISTS audit_events (
    event_id UUID PRIMARY KEY,
    parent_event_id UUID,
    run_id UUID,
    session_id UUID,
    actor_principal_id TEXT NOT NULL,
    actor_role TEXT NOT NULL,
    agent_name TEXT NOT NULL,
    action TEXT NOT NULL,
    patient_id TEXT NOT NULL,
    pack_domain TEXT,
    purpose TEXT NOT NULL,
    result TEXT NOT NULL,
    policy_version TEXT NOT NULL,
    evidence_refs_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    sanitized_summary TEXT NOT NULL,
    provider_request_id TEXT,
    meko_conversation_id TEXT,
    latency_ms BIGINT,
    input_tokens INTEGER,
    output_tokens INTEGER,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_audit_events_patient_time
    ON audit_events(patient_id, created_at DESC);

CREATE TABLE IF NOT EXISTS api_quota_usage (
    id BIGSERIAL PRIMARY KEY,
    provider TEXT NOT NULL CHECK (provider IN ('meko', 'gemini')),
    operation TEXT NOT NULL,
    datapack_id TEXT,
    status TEXT NOT NULL,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    latency_ms BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 7. Explicit Grants to Non-Owner Roles
GRANT USAGE ON SCHEMA public TO chartlock_app, chartlock_publisher;

GRANT SELECT ON principals, assignments, pack_bindings, observations, medication_events, billing_claims TO chartlock_app;
GRANT SELECT, INSERT, UPDATE ON sessions, workflow_runs, fact_versions, approvals, publication_outbox, decisions, decision_dependencies, clinical_documents TO chartlock_app;
GRANT SELECT, INSERT ON audit_events, api_quota_usage TO chartlock_app;
GRANT USAGE, SELECT ON SEQUENCE api_quota_usage_id_seq TO chartlock_app;

-- Publisher worker gets ONLY what it needs to verify & publish approved outbox entries
GRANT SELECT ON pack_bindings, assignments, principals TO chartlock_publisher;
GRANT SELECT, UPDATE ON publication_outbox, fact_versions TO chartlock_publisher;
GRANT SELECT, INSERT ON audit_events, api_quota_usage TO chartlock_publisher;
GRANT USAGE, SELECT ON SEQUENCE api_quota_usage_id_seq TO chartlock_publisher;

-- 8. Row-Level Security (FORCE RLS so even table owners/app roles respect policies)
ALTER TABLE clinical_documents ENABLE ROW LEVEL SECURITY;
ALTER TABLE clinical_documents FORCE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS clinical_documents_isolation ON clinical_documents;
CREATE POLICY clinical_documents_isolation ON clinical_documents
    USING (
        patient_id = current_setting('app.current_patient_id', true)
        AND current_setting('app.current_role', true) = 'clinical'
    );

ALTER TABLE billing_claims ENABLE ROW LEVEL SECURITY;
ALTER TABLE billing_claims FORCE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS billing_claims_isolation ON billing_claims;
CREATE POLICY billing_claims_isolation ON billing_claims
    USING (
        patient_id = current_setting('app.current_patient_id', true)
        AND current_setting('app.current_role', true) = 'billing'
    );

ALTER TABLE fact_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE fact_versions FORCE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS fact_versions_isolation ON fact_versions;
CREATE POLICY fact_versions_isolation ON fact_versions
    USING (
        patient_id = current_setting('app.current_patient_id', true)
        AND (
            current_setting('app.current_role', true) IN ('clinical', 'publisher')
            OR (
                current_setting('app.current_role', true) = 'pharmacy'
                AND status = 'published_verified'
            )
        )
    );

ALTER TABLE decisions ENABLE ROW LEVEL SECURITY;
ALTER TABLE decisions FORCE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS decisions_isolation ON decisions;
CREATE POLICY decisions_isolation ON decisions
    USING (
        patient_id = current_setting('app.current_patient_id', true)
        AND current_setting('app.current_role', true) IN ('clinical', 'pharmacy', 'billing')
        AND (
            current_setting('app.current_role', true) = role
            OR (current_setting('app.current_role', true) = 'clinical' AND role = 'pharmacy')
        )
    );
