-- ChartLock Phase 3 Additive Schema: Multi-Patient Profiles, Privileged Local Comparison, and Governance Indexes
-- Preserves 0001_initial_schema.sql, 0002_review.sql, 0003_phase2_corrections.sql, and 0004_phase2_repairs.sql untouched.

-- 1. Authorized patient directory (eliminates hardcoded P-101 demographics in gateways and UI)
CREATE TABLE IF NOT EXISTS patients (
    patient_id TEXT PRIMARY KEY,
    full_name TEXT NOT NULL,
    dob DATE NOT NULL,
    mrn TEXT NOT NULL UNIQUE,
    synthetic_banner TEXT NOT NULL DEFAULT 'Synthetic data · For demonstration only.',
    supports_addendum BOOLEAN NOT NULL DEFAULT FALSE,
    control_label TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

GRANT SELECT ON patients TO chartlock_app, chartlock_publisher;

-- 2. Explicit local demo comparison privilege separated from ordinary clinical/pharmacy/billing roles.
-- Ordinary roles keep can_compare_sessions = FALSE and have zero access to the privileged comparison endpoint.
-- The demo_coordinator role is excluded from clinical_documents, billing_claims, fact_versions, and decisions RLS policies.
ALTER TABLE principals
    ADD COLUMN IF NOT EXISTS can_compare_sessions BOOLEAN NOT NULL DEFAULT FALSE;

ALTER TABLE principals
    DROP CONSTRAINT IF EXISTS principals_role_check;
ALTER TABLE principals
    ADD CONSTRAINT principals_role_check
    CHECK (role IN ('clinical', 'pharmacy', 'billing', 'demo_coordinator'));

ALTER TABLE sessions
    DROP CONSTRAINT IF EXISTS sessions_role_check;
ALTER TABLE sessions
    ADD CONSTRAINT sessions_role_check
    CHECK (role IN ('clinical', 'pharmacy', 'billing', 'demo_coordinator'));

-- 3. Targeted indexes for multi-patient assignment checks and role-scoped single audit event verification (G05, G09)
CREATE INDEX IF NOT EXISTS idx_audit_events_patient_event
    ON audit_events(patient_id, event_id);

CREATE INDEX IF NOT EXISTS idx_assignments_principal_active
    ON assignments(principal_id, role, patient_id)
    WHERE revoked_at IS NULL;
