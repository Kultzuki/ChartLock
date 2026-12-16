"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { API_BASE, api } from "@/lib/api";
import type {
  AuditEventView,
  AuthenticatedPrincipal,
  BillingClaim,
  ClinicalDocument,
  ClinicalWorkspaceView,
  DecisionRecord,
  HealthStatus,
  HistoricalReplayView,
  PharmacyWorkspaceView,
  PolicyDenialReceipt,
  ProgressEvent,
} from "@/lib/types";
import { extractKeyVisitPassage } from "@/lib/format";
import { ActivityDrawer } from "@/components/workspace/ActivityDrawer";
import { BillingAccessPanel } from "@/components/workspace/BillingAccessPanel";
import { ChartHeader } from "@/components/workspace/ChartHeader";
import { ClinicalWorkspace } from "@/components/workspace/ClinicalWorkspace";
import { HistoricalReplayDrawer } from "@/components/workspace/HistoricalReplayDrawer";
import { PharmacyReviewPanel } from "@/components/workspace/PharmacyReviewPanel";
import { SourceNoteDrawer } from "@/components/workspace/SourceNoteDrawer";

export default function ChartLockWorkspacePage() {
  const [health, setHealth] = useState<HealthStatus | null>(null);
  const [principal, setPrincipal] = useState<AuthenticatedPrincipal | null>(null);
  const [loading, setLoading] = useState(true);
  const [switchingRole, setSwitchingRole] = useState(false);
  const [resetting, setResetting] = useState(false);
  const [apiError, setApiError] = useState<string | null>(null);

  // Clinical state (ONLY populated when server authenticates clinical role)
  const [clinicalWs, setClinicalWs] = useState<ClinicalWorkspaceView | null>(null);
  const [openSourceDocId, setOpenSourceDocId] = useState<string | null>(null);
  const [extracting, setExtracting] = useState(false);
  const [submittingDecision, setSubmittingDecision] = useState(false);
  const [creatingHandoff, setCreatingHandoff] = useState(false);
  const [loadingAddendum, setLoadingAddendum] = useState(false);
  const [proposingCorrection, setProposingCorrection] = useState(false);
  const [decisionError, setDecisionError] = useState<string | null>(null);
  const [progressEvents, setProgressEvents] = useState<ProgressEvent[]>([]);

  // Pharmacy state
  const [pharmacyWs, setPharmacyWs] = useState<PharmacyWorkspaceView | null>(null);
  const [runningPharmacy, setRunningPharmacy] = useState(false);
  const [pharmacyDenial, setPharmacyDenial] = useState<PolicyDenialReceipt | null>(null);

  // Billing state
  const [billingClaim, setBillingClaim] = useState<BillingClaim | null>(null);
  const [billingDecision, setBillingDecision] = useState<DecisionRecord | null>(null);
  const [loadingClaim, setLoadingClaim] = useState(false);
  const [billingDenial, setBillingDenial] = useState<PolicyDenialReceipt | null>(null);
  const [requestingBillingDenial, setRequestingBillingDenial] = useState(false);

  // Authorized Historical Replay Drawer
  const [replayOpen, setReplayOpen] = useState(false);
  const [replayLoading, setReplayLoading] = useState(false);
  const [replayError, setReplayError] = useState<string | null>(null);
  const [replayData, setReplayData] = useState<HistoricalReplayView | null>(null);
  const replayTriggerRef = useRef<HTMLButtonElement | null>(null);

  // Scoped activity drawer
  const [auditEvents, setAuditEvents] = useState<AuditEventView[]>([]);
  const [activityOpen, setActivityOpen] = useState(false);

  const generation = useRef(0);
  const sourceTriggerRef = useRef<HTMLButtonElement | null>(null);

  const loadRoleData = useCallback(async (role: AuthenticatedPrincipal["role"]) => {
    const current = ++generation.current;
    setApiError(null);
    setDecisionError(null);

    // Clear other roles' state immediately so nothing lingers across session switches
    if (role !== "clinical") {
      setClinicalWs(null);
      setOpenSourceDocId(null);
    }
    if (role !== "pharmacy") {
      setPharmacyWs(null);
      setPharmacyDenial(null);
    }
    if (role !== "billing") {
      setBillingClaim(null);
      setBillingDecision(null);
      setBillingDenial(null);
    }

    try {
      const [h, audit] = await Promise.all([api.health(), api.auditEvents("P-101")]);
      if (current !== generation.current) return;
      setHealth(h);
      setAuditEvents(audit.events);

      if (role === "clinical") {
        const ws = await api.clinicalWorkspace("P-101");
        if (current !== generation.current) return;
        setClinicalWs(ws);
      } else if (role === "pharmacy") {
        const ws = await api.pharmacyWorkspace("P-101");
        if (current !== generation.current) return;
        setPharmacyWs(ws);
      } else if (role === "billing") {
        const bws = await api.billingWorkspace("P-101");
        if (current !== generation.current) return;
        setBillingClaim(bws.claim);
        setBillingDecision(bws.latest_decision);
      }
    } catch (err) {
      if (current !== generation.current) return;
      setClinicalWs(null);
      setOpenSourceDocId(null);
      setPharmacyWs(null);
      setBillingClaim(null);
      setAuditEvents([]);
      setApiError(err instanceof Error ? err.message : "Failed to load workspace");
    }
  }, []);

  // Boot: check existing server session or establish initial Clinical demo session
  useEffect(() => {
    let cancelled = false;
    async function boot() {
      setLoading(true);
      try {
        const status = await api.health();
        if (cancelled) return;
        setHealth(status);
        let activePrincipal: AuthenticatedPrincipal;
        try {
          const res = await api.me();
          activePrincipal = res.principal;
        } catch {
          if (status.mode !== "fixture") {
            throw new Error(
              "Connected sign-in is disabled until trusted authentication is configured."
            );
          }
          const res = await api.login("clinician_1");
          activePrincipal = res.principal;
        }
        if (cancelled) return;
        setPrincipal(activePrincipal);
        await loadRoleData(activePrincipal.role);
      } catch (err) {
        if (!cancelled) {
          setApiError(
            err instanceof Error
              ? err.message
              : "Could not reach ChartLock API at " + API_BASE
          );
        }
      } finally {
        if (!cancelled) setLoading(false);
      }
    }
    boot();
    return () => {
      cancelled = true;
    };
  }, [loadRoleData]);

  const runId = clinicalWs?.latest_fact?.review.run_id;
  useEffect(() => {
    if (principal?.role !== "clinical" || !runId) return;
    const es = new EventSource(
      `${API_BASE}/api/events/stream?patient_id=P-101&run_id=${runId}`,
      { withCredentials: true }
    );
    const onProgress = (ev: MessageEvent) => {
      try {
        const parsed = JSON.parse(ev.data) as ProgressEvent;
        setProgressEvents((prev) => [...prev.slice(-15), parsed]);
      } catch {
        // ignore malformed keepalive
      }
    };
    es.addEventListener("progress", onProgress);
    return () => {
      es.removeEventListener("progress", onProgress);
      es.close();
    };
  }, [principal, runId]);

  // Poll clinical workspace briefly while publisher worker is processing outbox
  useEffect(() => {
    if (principal?.role !== "clinical") return;
    const status = clinicalWs?.latest_fact?.status;
    if (!status || !["approved_queued", "publishing", "ambiguous_reconciling"].includes(status)) {
      return;
    }
    let remaining = 40;
    const timer = setInterval(() => {
      if (--remaining === 0) {
        clearInterval(timer);
        setApiError("Sharing is still finishing. Refresh the workspace to check again.");
        return;
      }
      void loadRoleData("clinical");
    }, 800);
    return () => clearInterval(timer);
  }, [principal?.role, clinicalWs?.latest_fact?.status, loadRoleData]);

  const handleSwitchSession = async (username: string) => {
    if (health?.mode !== "fixture") return;
    generation.current++;
    setOpenSourceDocId(null);
    setReplayOpen(false);
    setReplayData(null);
    setReplayError(null);
    setActivityOpen(false);
    setAuditEvents([]);
    setProgressEvents([]);
    setClinicalWs(null);
    setPharmacyWs(null);
    setPharmacyDenial(null);
    setBillingClaim(null);
    setBillingDecision(null);
    setBillingDenial(null);
    setPrincipal(null);
    setSwitchingRole(true);
    try {
      await api.logout();
      const res = await api.login(username);
      setPrincipal(res.principal);
      await loadRoleData(res.principal.role);
    } catch (err) {
      setApiError(err instanceof Error ? err.message : "Could not switch demo role");
    } finally {
      setSwitchingRole(false);
    }
  };

  const handleResetFixture = async () => {
    setResetting(true);
    try {
      await api.resetFixture();
      setOpenSourceDocId(null);
      setProgressEvents([]);
      setPharmacyDenial(null);
      setBillingDenial(null);
      if (principal) {
        await loadRoleData(principal.role);
      }
    } catch (err) {
      setApiError(err instanceof Error ? err.message : "Could not restart demo");
    } finally {
      setResetting(false);
    }
  };

  const handleRunExtraction = async () => {
    setExtracting(true);
    setDecisionError(null);
    try {
      await api.clinicalExtract("P-101");
      await loadRoleData("clinical");
    } catch (err) {
      setDecisionError(err instanceof Error ? err.message : "Could not compare notes");
    } finally {
      setExtracting(false);
    }
  };

  const handleDecision = async (approve: boolean) => {
    if (!clinicalWs?.latest_fact) return;
    setSubmittingDecision(true);
    setDecisionError(null);
    try {
      await api.clinicalDecision("P-101", clinicalWs.latest_fact.fact_id, {
        fact_version: clinicalWs.latest_fact.version,
        approve,
        reason: approve
          ? "Clinician reviewed conflicting notes and approved minimal reported-reaction disclosure."
          : "Clinician rejected disclosure pending direct patient verification.",
        expected_review: clinicalWs.latest_fact.review.digest,
      });
      await loadRoleData("clinical");
    } catch (err) {
      if ((err as { status?: number }).status === 409) {
        await loadRoleData("clinical");
        setDecisionError(
          "The preview changed before your decision was saved. Check the refreshed details before deciding."
        );
      } else {
        setDecisionError(err instanceof Error ? err.message : "Could not save decision");
      }
    } finally {
      setSubmittingDecision(false);
    }
  };

  const handleCreateHandoff = async () => {
    setCreatingHandoff(true);
    setDecisionError(null);
    try {
      await api.clinicalHandoff("P-101", clinicalWs?.current_pharmacy_decision?.decision_id);
      await loadRoleData("clinical");
    } catch (err) {
      setDecisionError(err instanceof Error ? err.message : "Could not save clinical handoff");
    } finally {
      setCreatingHandoff(false);
    }
  };

  const handleLoadAddendum = async () => {
    setLoadingAddendum(true);
    setDecisionError(null);
    try {
      await api.clinicalLoadAddendum("P-101");
      await loadRoleData("clinical");
    } catch (err) {
      setDecisionError(err instanceof Error ? err.message : "Could not load signed addendum");
    } finally {
      setLoadingAddendum(false);
    }
  };

  const handleProposeCorrection = async () => {
    setProposingCorrection(true);
    setDecisionError(null);
    try {
      await api.clinicalProposeCorrection("P-101");
      await loadRoleData("clinical");
    } catch (err) {
      setDecisionError(err instanceof Error ? err.message : "Could not prepare withdrawal");
    } finally {
      setProposingCorrection(false);
    }
  };

  const handleInspectDecision = async (
    decisionId: string,
    triggerEl: HTMLButtonElement | null
  ) => {
    replayTriggerRef.current = triggerEl;
    setReplayOpen(true);
    setReplayLoading(true);
    setReplayError(null);
    setReplayData(null);
    try {
      const data = await api.decisionReplay("P-101", decisionId);
      setReplayData(data);
    } catch (err) {
      setReplayError(err instanceof Error ? err.message : "Could not verify historical decision");
    } finally {
      setReplayLoading(false);
    }
  };

  const handleCloseReplay = useCallback(() => {
    setReplayOpen(false);
    setReplayData(null);
    setReplayError(null);
    window.requestAnimationFrame(() => {
      replayTriggerRef.current?.focus();
    });
  }, []);

  const handleRunPharmacyCheck = async () => {
    setRunningPharmacy(true);
    try {
      const result = await api.pharmacyReconcile("P-101");
      await loadRoleData("pharmacy");
      setPharmacyWs(
        (ws) =>
          ws && {
            ...ws,
            latest_evaluation: result.evaluation,
            meko_trace_ref: result.meko_trace_ref,
          }
      );
    } catch {
      setPharmacyWs(null);
      setApiError(
        "Shared history is unavailable right now. Try checking again when the source responds."
      );
    } finally {
      setRunningPharmacy(false);
    }
  };

  const handlePharmacyRawSource = async () => {
    const receipt = await api.pharmacyRequestClinicalSource("P-101");
    setPharmacyDenial(receipt);
    const audit = await api.auditEvents("P-101");
    setAuditEvents(audit.events);
  };

  const handleBillingFetchClaim = async () => {
    setLoadingClaim(true);
    try {
      const bws = await api.billingWorkspace("P-101");
      setBillingClaim(bws.claim);
      setBillingDecision(bws.latest_decision);
      const audit = await api.auditEvents("P-101");
      setAuditEvents(audit.events);
    } finally {
      setLoadingClaim(false);
    }
  };

  const handleBillingDenyClinical = async () => {
    setRequestingBillingDenial(true);
    try {
      const receipt = await api.billingRequestClinicalNote("P-101");
      setBillingDenial(receipt);
      const audit = await api.auditEvents("P-101");
      setAuditEvents(audit.events);
    } finally {
      setRequestingBillingDenial(false);
    }
  };

  const handleOpenSource = (doc: ClinicalDocument, triggerEl: HTMLButtonElement | null) => {
    sourceTriggerRef.current = triggerEl;
    setOpenSourceDocId(doc.document_id);
  };

  const handleCloseSource = useCallback(() => {
    setOpenSourceDocId(null);
    window.requestAnimationFrame(() => {
      sourceTriggerRef.current?.focus();
    });
  }, []);

  const openSourceDoc =
    principal?.role === "clinical" && clinicalWs && openSourceDocId
      ? clinicalWs.documents.find((d) => d.document_id === openSourceDocId) ?? null
      : null;

  const highlightQuotes = clinicalWs
    ? clinicalWs.documents
        .map((d) => extractKeyVisitPassage(d))
        .filter((q): q is string => Boolean(q))
    : [];

  return (
    <div className="flex min-h-screen flex-col bg-[#F7F7F2]">
      <ChartHeader
        principal={principal}
        health={health}
        activityCount={auditEvents.length}
        switchingRole={switchingRole}
        resetting={resetting}
        onSwitchSession={handleSwitchSession}
        onOpenActivity={() => setActivityOpen(true)}
        onResetFixture={handleResetFixture}
      />

      <main className="flex-1 pb-12">
        {apiError && (
          <div className="mx-auto max-w-[1000px] px-4 pt-5 sm:px-6 lg:px-8">
            <div
              role="alert"
              className="rounded-xl border border-[#F0C4C4] bg-[#FDF2F2] p-4 text-[14px] text-[#A63232]"
            >
              {apiError}
            </div>
          </div>
        )}

        {loading || switchingRole ? (
          <div
            className="mx-auto max-w-[1000px] space-y-6 px-4 py-8 sm:px-6 lg:px-8"
            aria-busy="true"
            aria-label="Loading workspace"
          >
            <div className="flex items-center justify-between gap-4">
              <div className="space-y-2">
                <div className="h-7 w-48 animate-pulse rounded-lg bg-[#E3E5DF]" />
                <div className="h-4 w-64 animate-pulse rounded bg-[#ECEEE8]" />
              </div>
              <div className="h-7 w-28 animate-pulse rounded-full bg-[#E3E5DF]" />
            </div>
            <div className="h-24 animate-pulse rounded-xl border border-[#E3E5DF] bg-white" />
            <div className="grid gap-4 md:grid-cols-2">
              <div className="h-40 animate-pulse rounded-xl border border-[#E3E5DF] bg-white" />
              <div className="h-40 animate-pulse rounded-xl border border-[#E3E5DF] bg-white" />
            </div>
          </div>
        ) : principal?.role === "clinical" && clinicalWs ? (
          <ClinicalWorkspace
            workspace={clinicalWs}
            extracting={extracting}
            submittingDecision={submittingDecision}
            creatingHandoff={creatingHandoff}
            loadingAddendum={loadingAddendum}
            proposingCorrection={proposingCorrection}
            decisionError={decisionError}
            progressEvents={progressEvents}
            onRunExtraction={handleRunExtraction}
            onApprove={() => handleDecision(true)}
            onReject={() => handleDecision(false)}
            onCreateHandoff={handleCreateHandoff}
            onLoadAddendum={handleLoadAddendum}
            onProposeCorrection={handleProposeCorrection}
            onOpenSource={handleOpenSource}
            onOpenActivity={() => setActivityOpen(true)}
            onInspectDecision={handleInspectDecision}
            onSwitchToPharmacy={() => handleSwitchSession("pharmacist_1")}
            onSwitchToBilling={() => handleSwitchSession("billing_1")}
          />
        ) : principal?.role === "pharmacy" ? (
          <PharmacyReviewPanel
            workspace={pharmacyWs}
            running={runningPharmacy}
            denialReceipt={pharmacyDenial}
            onRunFreshCheck={handleRunPharmacyCheck}
            onRequestRawSource={handlePharmacyRawSource}
            onInspectDecision={handleInspectDecision}
          />
        ) : principal?.role === "billing" ? (
          <BillingAccessPanel
            claim={billingClaim}
            billingDecision={billingDecision}
            loadingClaim={loadingClaim}
            denialReceipt={billingDenial}
            requestingDenial={requestingBillingDenial}
            onFetchClaim={handleBillingFetchClaim}
            onRequestClinicalNote={handleBillingDenyClinical}
          />
        ) : null}
      </main>

      {/* Source Note Drawer (Clinical only) */}
      <SourceNoteDrawer
        document={openSourceDoc}
        highlightQuotes={highlightQuotes}
        onClose={handleCloseSource}
      />

      {/* Authorized Historical Replay Drawer */}
      <HistoricalReplayDrawer
        open={replayOpen}
        loading={replayLoading}
        error={replayError}
        replay={replayData}
        onClose={handleCloseReplay}
      />

      {/* Scoped Activity Drawer */}
      {principal && (
        <ActivityDrawer
          open={activityOpen}
          events={auditEvents}
          role={principal.role}
          mode={health?.mode ?? "fixture"}
          onClose={() => setActivityOpen(false)}
        />
      )}
    </div>
  );
}
