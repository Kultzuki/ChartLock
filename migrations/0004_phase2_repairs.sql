-- ChartLock Phase 2 Repair Additive Schema
-- Preserves 0001_initial_schema.sql, 0002_review.sql, and 0003_phase2_corrections.sql.
-- 1. Separately protected, immutable decision integrity records
-- 2. Column-level UPDATE restriction on decisions for chartlock_app (fixed fields protected; lifecycle updates allowed)
-- 3. Append-only protection on decision_dependencies for chartlock_app
-- 4. Exact scoped lookup indexes independent of recent activity pagination

CREATE TABLE IF NOT EXISTS decision_integrity (
    decision_id UUID PRIMARY KEY REFERENCES decisions(decision_id),
    patient_id TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('clinical', 'pharmacy', 'billing')),
    seal_version TEXT NOT NULL DEFAULT 'v1',
    seal_sha256 TEXT NOT NULL,
    dependencies_sha256 TEXT NOT NULL,
    approval_id UUID REFERENCES approvals(approval_id),
    approval_sha256 TEXT,
    artifact_canonical_bytes BYTEA,
    sealed_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Integrity records are immutable after insert (append-only seal).
CREATE OR REPLACE FUNCTION preserve_decision_integrity() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'decision_integrity records are immutable';
END $$;

DROP TRIGGER IF EXISTS decision_integrity_immutable ON decision_integrity;
CREATE TRIGGER decision_integrity_immutable
    BEFORE UPDATE ON decision_integrity
    FOR EACH ROW EXECUTE FUNCTION preserve_decision_integrity();

GRANT SELECT, INSERT ON decision_integrity TO chartlock_app;
REVOKE UPDATE, DELETE ON decision_integrity FROM chartlock_app;

ALTER TABLE decision_integrity ENABLE ROW LEVEL SECURITY;
ALTER TABLE decision_integrity FORCE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS decision_integrity_isolation ON decision_integrity;
CREATE POLICY decision_integrity_isolation ON decision_integrity
    USING (
        patient_id = current_setting('app.current_patient_id', true)
        AND current_setting('app.current_role', true) IN ('clinical', 'pharmacy', 'billing')
        AND (
            current_setting('app.current_role', true) = role
            OR (current_setting('app.current_role', true) = 'clinical' AND role = 'pharmacy')
        )
    );

-- Protect fixed decision fields from chartlock_app while allowing lifecycle updates
REVOKE UPDATE ON decisions FROM chartlock_app;
GRANT UPDATE(
    status,
    outdated_at,
    outdated_reason,
    outdated_by_fact_id,
    outdated_by_fact_version,
    superseded_by_decision_id
) ON decisions TO chartlock_app;

-- Keep dependency links append-only for chartlock_app
REVOKE UPDATE, DELETE ON decision_dependencies FROM chartlock_app;

-- Exact scoped lookup indexes so current decisions, replay, and invalidation never rely on LIMIT 25 activity lists
CREATE INDEX IF NOT EXISTS idx_decisions_exact_current_fact
    ON decisions(patient_id, role, status, mode, order_id, fact_id, fact_version, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_decisions_unreplaced_outdated
    ON decisions(patient_id, role, mode, status, created_at DESC)
    WHERE status = 'outdated' AND superseded_by_decision_id IS NULL;

-- Allow Nebius Token Factory in api_quota_usage alongside Meko and Gemini
ALTER TABLE api_quota_usage
    DROP CONSTRAINT IF EXISTS api_quota_usage_provider_check;
ALTER TABLE api_quota_usage
    ADD CONSTRAINT api_quota_usage_provider_check
    CHECK (provider IN ('meko', 'gemini', 'nebius'));
