-- Pre-repair approvals have no verified preview binding. Never infer one retrospectively.
ALTER TABLE fact_versions ADD COLUMN review jsonb;
ALTER TABLE approvals ADD COLUMN review_digest text;
ALTER TABLE publication_outbox ADD COLUMN delivery_started boolean NOT NULL DEFAULT false;
GRANT SELECT ON workflow_runs, approvals TO chartlock_publisher;
REVOKE UPDATE ON fact_versions FROM chartlock_app, chartlock_publisher;
GRANT UPDATE(status,updated_at) ON fact_versions TO chartlock_app, chartlock_publisher;
REVOKE UPDATE ON approvals, publication_outbox, clinical_documents FROM chartlock_app;

-- Serialize source revision insertion and authorization changes with approval.
CREATE FUNCTION serialize_review_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_advisory_xact_lock(8822);
    RETURN NEW;
END $$;
CREATE TRIGGER serialize_sources BEFORE INSERT OR UPDATE ON clinical_documents FOR EACH ROW EXECUTE FUNCTION serialize_review_change();
CREATE TRIGGER serialize_assignment BEFORE UPDATE ON assignments FOR EACH ROW EXECUTE FUNCTION serialize_review_change();
CREATE TRIGGER serialize_role BEFORE UPDATE ON principals FOR EACH ROW EXECUTE FUNCTION serialize_review_change();
CREATE TRIGGER serialize_pack BEFORE UPDATE ON pack_bindings FOR EACH ROW EXECUTE FUNCTION serialize_review_change();

-- A new clinical record version is an INSERT. Owner maintenance may still
-- attach a remote indexing reference to an existing source.
CREATE FUNCTION preserve_source_version() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (to_jsonb(NEW) - 'meko_document_key') IS DISTINCT FROM (to_jsonb(OLD) - 'meko_document_key') THEN
        RAISE EXCEPTION 'Insert a new document version';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER source_revision BEFORE UPDATE ON clinical_documents FOR EACH ROW EXECUTE FUNCTION preserve_source_version();

-- Only app-created demo workflows are resettable. Imported control runs
-- with the same patient, mode and workflow type are outside that namespace.
ALTER TABLE workflow_runs ADD COLUMN fixture_scope text;
