-- ChartLock Phase 2 Additive Schema: Corrections, Dependency Propagation & Historical Replay
-- Preserves 0001_initial_schema.sql and 0002_review.sql invariants and non-owner role grants.

-- 1. Withdrawal / correction metadata on fact_versions (immutable after insert; only status/updated_at remain updatable)
ALTER TABLE fact_versions
    ADD COLUMN IF NOT EXISTS is_withdrawal BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS correction_reason TEXT,
    ADD COLUMN IF NOT EXISTS correction_signer TEXT,
    ADD COLUMN IF NOT EXISTS correction_signed_at TIMESTAMPTZ;

-- 2. Explicit version-bound decision metadata, invalidation state, and frozen replay snapshots
ALTER TABLE decisions
    ADD COLUMN IF NOT EXISTS mode TEXT NOT NULL DEFAULT 'fixture'
        CHECK (mode IN ('fixture', 'integration', 'live')),
    ADD COLUMN IF NOT EXISTS fixture_scope TEXT,
    ADD COLUMN IF NOT EXISTS publication_id TEXT,
    ADD COLUMN IF NOT EXISTS evidence_snapshot_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    ADD COLUMN IF NOT EXISTS outdated_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS outdated_reason TEXT,
    ADD COLUMN IF NOT EXISTS outdated_by_fact_id TEXT,
    ADD COLUMN IF NOT EXISTS outdated_by_fact_version INTEGER,
    ADD COLUMN IF NOT EXISTS superseded_by_decision_id UUID REFERENCES decisions(decision_id),
    ADD COLUMN IF NOT EXISTS artifact_filename TEXT,
    ADD COLUMN IF NOT EXISTS artifact_content_hash TEXT;

CREATE INDEX IF NOT EXISTS idx_decisions_patient_role_status
    ON decisions(patient_id, role, status, created_at DESC);

-- 3. Explicit dependency graph metadata & indexes for direct + indirect recursive propagation
ALTER TABLE decision_dependencies
    ADD COLUMN IF NOT EXISTS depends_on_publication_id TEXT,
    ADD COLUMN IF NOT EXISTS dependency_kind TEXT NOT NULL DEFAULT 'direct'
        CHECK (dependency_kind IN ('direct', 'indirect'));

CREATE INDEX IF NOT EXISTS idx_decision_deps_fact
    ON decision_dependencies(depends_on_fact_id, depends_on_fact_version);

CREATE INDEX IF NOT EXISTS idx_decision_deps_decision
    ON decision_dependencies(depends_on_decision_id);

CREATE INDEX IF NOT EXISTS idx_decision_deps_owner
    ON decision_dependencies(decision_id);
