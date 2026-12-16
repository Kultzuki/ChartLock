"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { API_BASE, api } from "@/lib/api";
import type {
  AccessComparisonView as AccessComparisonData,
  ActiveScreen,
  AuditEventView,
  AuthenticatedPrincipal,
  BillingWorkspaceView,
  ClinicalDocument,
  ClinicalWorkspaceView,
  DecisionTimelineView as DecisionTimelineData,
  EvidenceChecksView,
  HealthStatus,
  HistoricalReplayView,
  PatientProfile,
  PharmacyWorkspaceView,
  PolicyDenialReceipt,
  ProgressEvent,
  VerifiedArtifactDownload,
} from "@/lib/types";
import { extractKeyVisitPassage } from "@/lib/format";
import { AccessComparisonView } from "@/components/workspace/AccessComparisonView";
import { ActivityDrawer } from "@/components/workspace/ActivityDrawer";
import { BillingAccessPanel } from "@/components/workspace/BillingAccessPanel";
import { ChartHeader } from "@/components/workspace/ChartHeader";
import { ClinicalWorkspace } from "@/components/workspace/ClinicalWorkspace";
import { DecisionTimelineView } from "@/components/workspace/DecisionTimelineView";
import { HistoricalReplayDrawer } from "@/components/workspace/HistoricalReplayDrawer";
import { PharmacyReviewPanel } from "@/components/workspace/PharmacyReviewPanel";
import { SourceNoteDrawer } from "@/components/workspace/SourceNoteDrawer";

export default function ChartLockWorkspacePage() {
  const [health, setHealth] = useState<HealthStatus | null>(null);
  const [principal, setPrincipal] = useState<AuthenticatedPrincipal | null>(null);
  const [patients, setPatients] = useState<PatientProfile[]>([]);
  const [selectedPatientId, setSelectedPatientId] = useState<string>("P-101");
  const [activeScreen, setActiveScreen] = useState<ActiveScreen>("workspace");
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
  const [noPatientAssertionNotice, setNoPatientAssertionNotice] = useState<string | null>(null);
  const [progressEvents, setProgressEvents] = useState<ProgressEvent[]>([]);

  // Pharmacy state
  const [pharmacyWs, setPharmacyWs] = useState<PharmacyWorkspaceView | null>(null);
  const [runningPharmacy, setRunningPharmacy] = useState(false);
  const [pharmacyDenial, setPharmacyDenial] = useState<PolicyDenialReceipt | null>(null);

  // Billing state
  const [billingWs, setBillingWs] = useState<BillingWorkspaceView | null>(null);
  const [loadingClaim, setLoadingClaim] = useState(false);
  const [billingDenial, setBillingDenial] = useState<PolicyDenialReceipt | null>(null);
  const [requestingBillingDenial, setRequestingBillingDenial] = useState(false);

  // Privileged Access Comparison state (ONLY populated under demo_coordinator session)
  const [comparisonData, setComparisonData] = useState<AccessComparisonData | null>(null);
  const [loadingComparison, setLoadingComparison] = useState(false);
  const [comparisonError, setComparisonError] = useState<string | null>(null);

  // Role-scoped Decision Timeline & Phase 4 Evidence Quality state
  const [timelineData, setTimelineData] = useState<DecisionTimelineData | null>(null);
  const [evidenceChecks, setEvidenceChecks] = useState<EvidenceChecksView | null>(null);
  const [loadingTimeline, setLoadingTimeline] = useState(false);
  const [timelineError, setTimelineError] = useState<string | null>(null);

  // Authorized Historical Replay Drawer
  const [replayOpen, setReplayOpen] = useState(false);
  const [replayLoading, setReplayLoading] = useState(false);
  const [replayError, setReplayError] = useState<string | null>(null);
  const [replayData, setReplayData] = useState<HistoricalReplayView | null>(null);
  const replayTriggerRef = useRef<HTMLButtonElement | null>(null);

  // Scoped activity drawer
  const [auditEvents, setAuditEvents] = useState<AuditEventView[]>([]);
  const [activityOpen, setActivityOpen] = useState(false);

  // Separate identity/patient epoch guard from per-operation sequence counters so
  // late/out-of-order responses can NEVER overwrite a different patient, role, or screen.
  const sessionEpoch = useRef(0);
  const loadSeq = useRef(0);
  const pharmacyCheckSeq = useRef(0);
  const replaySeq = useRef(0);
  const sessionAbortRef = useRef<AbortController | null>(null);
  const replayAbortRef = useRef<AbortController | null>(null);
  const switchSeqRef = useRef(0);
  const sourceTriggerRef = useRef<HTMLButtonElement | null>(null);

  const isAbortError = (err: unknown): boolean =>
    err instanceof DOMException && err.name === "AbortError";

  const clearTransientUiState = useCallback(() => {
    setOpenSourceDocId(null);
    setReplayOpen(false);
    setReplayLoading(false);
    setReplayData(null);
    setReplayError(null);
    setActivityOpen(false);
    setAuditEvents([]);
    setProgressEvents([]);
    setApiError(null);
    setDecisionError(null);
    setNoPatientAssertionNotice(null);
    setPharmacyDenial(null);
    setBillingDenial(null);
    setTimelineError(null);
    setComparisonError(null);
  }, []);

  const loadForIdentity = useCallback(
    async (
      role: AuthenticatedPrincipal["role"],
      patientId: string,
      screen: ActiveScreen
    ) => {
      const epoch = sessionEpoch.current;
      const currentLoad = ++loadSeq.current;
      sessionAbortRef.current?.abort();
      const controller = new AbortController();
      sessionAbortRef.current = controller;
      setApiError(null);
      setDecisionError(null);

      // Clear other roles' state immediately so nothing lingers across switches
      if (role !== "clinical") {
        setClinicalWs(null);
        setOpenSourceDocId(null);
        setNoPatientAssertionNotice(null);
      }
      if (role !== "pharmacy") {
        setPharmacyWs(null);
        setPharmacyDenial(null);
      }
      if (role !== "billing") {
        setBillingWs(null);
        setBillingDenial(null);
      }
      if (role !== "demo_coordinator") {
        setComparisonData(null);
        setComparisonError(null);
      }

      try {
        const h = await api.health();
        if (epoch !== sessionEpoch.current || currentLoad !== loadSeq.current) return;
        setHealth(h);

        if (role === "demo_coordinator") {
          setAuditEvents([]);
          setTimelineData(null);
          setEvidenceChecks(null);
          if (screen === "comparison") {
            setLoadingComparison(true);
            setComparisonError(null);
            try {
              const cmp = await api.privilegedAccessComparison(patientId, controller.signal);
              if (epoch !== sessionEpoch.current || currentLoad !== loadSeq.current) return;
              setComparisonData(cmp);
            } catch (err) {
              if (
                !isAbortError(err) &&
                epoch === sessionEpoch.current &&
                currentLoad === loadSeq.current
              ) {
                setComparisonError(
                  err instanceof Error ? err.message : "Could not load access comparison"
                );
              }
            } finally {
              if (epoch === sessionEpoch.current && currentLoad === loadSeq.current) {
                setLoadingComparison(false);
              }
            }
          }
          return;
        }

        const audit = await api.auditEvents(patientId, controller.signal);
        if (epoch !== sessionEpoch.current || currentLoad !== loadSeq.current) return;
        setAuditEvents(audit.events);

        if (screen === "timeline") {
          setLoadingTimeline(true);
          setTimelineError(null);
          try {
            const [tl, evChecks, cws] = await Promise.all([
              api.decisionTimeline(patientId, controller.signal),
              api.evidenceChecks(patientId, controller.signal),
              role === "clinical"
                ? api.clinicalWorkspace(patientId, controller.signal)
                : Promise.resolve(null),
            ]);
            if (epoch !== sessionEpoch.current || currentLoad !== loadSeq.current) return;
            setTimelineData(tl);
            setEvidenceChecks(evChecks);
            if (cws) setClinicalWs(cws);
          } catch (err) {
            if (
              !isAbortError(err) &&
              epoch === sessionEpoch.current &&
              currentLoad === loadSeq.current
            ) {
              setTimelineError(
                err instanceof Error ? err.message : "Could not load decision timeline"
              );
            }
          } finally {
            if (epoch === sessionEpoch.current && currentLoad === loadSeq.current) {
              setLoadingTimeline(false);
            }
          }
          return;
        }

        if (screen === "comparison") {
          // Ordinary session on comparison screen: never fetch privileged multi-role data
          setComparisonData(null);
          return;
        }

        if (role === "clinical") {
          const ws = await api.clinicalWorkspace(patientId, controller.signal);
          if (epoch !== sessionEpoch.current || currentLoad !== loadSeq.current) return;
          setClinicalWs(ws);
        } else if (role === "pharmacy") {
          const ws = await api.pharmacyWorkspace(patientId, controller.signal);
          if (epoch !== sessionEpoch.current || currentLoad !== loadSeq.current) return;
          setPharmacyWs(ws);
        } else if (role === "billing") {
          const bws = await api.billingWorkspace(patientId, controller.signal);
          if (epoch !== sessionEpoch.current || currentLoad !== loadSeq.current) return;
          setBillingWs(bws);
        }
      } catch (err) {
        if (isAbortError(err) || epoch !== sessionEpoch.current || currentLoad !== loadSeq.current) {
          return;
        }
        setClinicalWs(null);
        setOpenSourceDocId(null);
        setPharmacyWs(null);
        setBillingWs(null);
        setTimelineData(null);
        setEvidenceChecks(null);
        setAuditEvents([]);
        setApiError(err instanceof Error ? err.message : "Failed to load workspace");
      }
    },
    []
  );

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
        const plist = await api.patients();
        if (cancelled) return;
        setPatients(plist.patients);
        const initialPatient = plist.patients[0]?.patient_id ?? "P-101";
        setSelectedPatientId(initialPatient);
        const initialScreen: ActiveScreen =
          activePrincipal.role === "demo_coordinator" ? "comparison" : "workspace";
        setActiveScreen(initialScreen);
        await loadForIdentity(activePrincipal.role, initialPatient, initialScreen);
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
  }, [loadForIdentity]);

  // Clinical SSE stream — strictly scoped by active patient AND clinical run_id
  const runId = clinicalWs?.latest_fact?.review.run_id;
  const clinicalPatientId = clinicalWs?.patient_id;
  useEffect(() => {
    if (
      principal?.role !== "clinical" ||
      !runId ||
      !clinicalPatientId ||
      clinicalPatientId !== selectedPatientId
    ) {
      return;
    }
    const es = new EventSource(
      `${API_BASE}/api/events/stream?patient_id=${encodeURIComponent(selectedPatientId)}&run_id=${encodeURIComponent(runId)}`,
      { withCredentials: true }
    );
    const onProgress = (ev: MessageEvent) => {
      try {
        const parsed = JSON.parse(ev.data) as ProgressEvent;
        if (parsed.patient_id === selectedPatientId) {
          setProgressEvents((prev) => [...prev.slice(-15), parsed]);
        }
      } catch {
        // ignore malformed keepalive
      }
    };
    es.addEventListener("progress", onProgress);
    return () => {
      es.removeEventListener("progress", onProgress);
      es.close();
    };
  }, [principal, runId, clinicalPatientId, selectedPatientId]);

  // Poll clinical workspace briefly while publisher worker is processing outbox
  useEffect(() => {
    if (principal?.role !== "clinical" || activeScreen !== "workspace") return;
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
      void loadForIdentity("clinical", selectedPatientId, "workspace");
    }, 800);
    return () => clearInterval(timer);
  }, [principal?.role, activeScreen, clinicalWs?.latest_fact?.status, selectedPatientId, loadForIdentity]);

  const handleSwitchSession = async (username: string, targetScreen?: ActiveScreen) => {
    if (health?.mode !== "fixture") return;
    const switchEpoch = ++sessionEpoch.current;
    const switchSeq = ++switchSeqRef.current;
    loadSeq.current++;
    pharmacyCheckSeq.current++;
    replaySeq.current++;
    sessionAbortRef.current?.abort();
    replayAbortRef.current?.abort();
    clearTransientUiState();
    setClinicalWs(null);
    setPharmacyWs(null);
    setRunningPharmacy(false);
    setBillingWs(null);
    setComparisonData(null);
    setTimelineData(null);
    setEvidenceChecks(null);
    setPrincipal(null);
    setSwitchingRole(true);
    try {
      await api.logout();
      const res = await api.login(username);
      if (switchEpoch !== sessionEpoch.current) return;
      setPrincipal(res.principal);
      const plist = await api.patients();
      if (switchEpoch !== sessionEpoch.current) return;
      setPatients(plist.patients);
      const nextPatient = plist.patients.some((p) => p.patient_id === selectedPatientId)
        ? selectedPatientId
        : (plist.patients[0]?.patient_id ?? "P-101");
      setSelectedPatientId(nextPatient);
      const nextScreen: ActiveScreen =
        targetScreen ??
        (res.principal.role === "demo_coordinator"
          ? "comparison"
          : activeScreen === "comparison"
            ? "workspace"
            : activeScreen);
      setActiveScreen(nextScreen);
      await loadForIdentity(res.principal.role, nextPatient, nextScreen);
    } catch (err) {
      if (switchEpoch !== sessionEpoch.current) return;
      setApiError(err instanceof Error ? err.message : "Could not switch demo role");
    } finally {
      if (switchSeq === switchSeqRef.current) {
        setSwitchingRole(false);
      }
    }
  };

  const handleSelectPatient = async (nextPatientId: string) => {
    if (switchingRole || nextPatientId === selectedPatientId) return;
    ++sessionEpoch.current;
    loadSeq.current++;
    pharmacyCheckSeq.current++;
    replaySeq.current++;
    sessionAbortRef.current?.abort();
    replayAbortRef.current?.abort();
    clearTransientUiState();
    setClinicalWs(null);
    setPharmacyWs(null);
    setRunningPharmacy(false);
    setBillingWs(null);
    setComparisonData(null);
    setTimelineData(null);
    setEvidenceChecks(null);
    setSelectedPatientId(nextPatientId);
    if (principal) {
      await loadForIdentity(principal.role, nextPatientId, activeScreen);
    }
  };

  const handleSelectScreen = async (nextScreen: ActiveScreen) => {
    if (switchingRole || nextScreen === activeScreen) return;
    // Leaving privileged comparison while signed in as demo_coordinator returns to clinician_1 cleanly
    if (principal?.role === "demo_coordinator" && nextScreen === "workspace") {
      await handleSwitchSession("clinician_1", "workspace");
      return;
    }
    ++sessionEpoch.current;
    loadSeq.current++;
    replaySeq.current++;
    sessionAbortRef.current?.abort();
    replayAbortRef.current?.abort();
    setOpenSourceDocId(null);
    setReplayOpen(false);
    setReplayData(null);
    setReplayError(null);
    setApiError(null);
    setDecisionError(null);
    setActiveScreen(nextScreen);
    if (principal) {
      await loadForIdentity(principal.role, selectedPatientId, nextScreen);
    }
  };

  const handleResetFixture = async () => {
    const resetEpoch = ++sessionEpoch.current;
    loadSeq.current++;
    pharmacyCheckSeq.current++;
    replaySeq.current++;
    sessionAbortRef.current?.abort();
    replayAbortRef.current?.abort();
    setResetting(true);
    try {
      await api.resetFixture(selectedPatientId);
      if (resetEpoch !== sessionEpoch.current) return;
      clearTransientUiState();
      if (principal) {
        await loadForIdentity(principal.role, selectedPatientId, activeScreen);
      }
    } catch (err) {
      if (resetEpoch !== sessionEpoch.current) return;
      setApiError(err instanceof Error ? err.message : "Could not restart demo");
    } finally {
      if (resetEpoch === sessionEpoch.current) {
        setResetting(false);
      }
    }
  };

  const handleRunExtraction = async () => {
    const reqEpoch = sessionEpoch.current;
    const reqPatient = selectedPatientId;
    setExtracting(true);
    setDecisionError(null);
    setNoPatientAssertionNotice(null);
    try {
      await api.clinicalExtract(reqPatient);
      if (reqEpoch !== sessionEpoch.current) return;
      await loadForIdentity("clinical", reqPatient, "workspace");
    } catch (err) {
      if (reqEpoch !== sessionEpoch.current) return;
      const msg = err instanceof Error ? err.message : "Could not compare notes";
      if (msg.toLowerCase().includes("family history only")) {
        setNoPatientAssertionNotice(msg);
        await loadForIdentity("clinical", reqPatient, "workspace");
      } else {
        setDecisionError(msg);
      }
    } finally {
      if (reqEpoch === sessionEpoch.current) {
        setExtracting(false);
      }
    }
  };

  const handleDecision = async (approve: boolean) => {
    if (!clinicalWs?.latest_fact) return;
    const reqEpoch = sessionEpoch.current;
    const reqPatient = selectedPatientId;
    setSubmittingDecision(true);
    setDecisionError(null);
    try {
      await api.clinicalDecision(reqPatient, clinicalWs.latest_fact.fact_id, {
        fact_version: clinicalWs.latest_fact.version,
        approve,
        reason: approve
          ? "Clinician reviewed conflicting notes and approved minimal reported-reaction disclosure."
          : "Clinician rejected disclosure pending direct patient verification.",
        expected_review: clinicalWs.latest_fact.review.digest,
      });
      if (reqEpoch !== sessionEpoch.current) return;
      await loadForIdentity("clinical", reqPatient, "workspace");
    } catch (err) {
      if (reqEpoch !== sessionEpoch.current) return;
      if ((err as { status?: number }).status === 409) {
        await loadForIdentity("clinical", reqPatient, "workspace");
        setDecisionError(
          "The preview changed before your decision was saved. Check the refreshed details before deciding."
        );
      } else {
        setDecisionError(err instanceof Error ? err.message : "Could not save decision");
      }
    } finally {
      if (reqEpoch === sessionEpoch.current) {
        setSubmittingDecision(false);
      }
    }
  };

  const handleCreateHandoff = async () => {
    const reqEpoch = sessionEpoch.current;
    const reqPatient = selectedPatientId;
    setCreatingHandoff(true);
    setDecisionError(null);
    try {
      await api.clinicalHandoff(reqPatient, clinicalWs?.current_pharmacy_decision?.decision_id);
      if (reqEpoch !== sessionEpoch.current) return;
      await loadForIdentity("clinical", reqPatient, "workspace");
    } catch (err) {
      if (reqEpoch !== sessionEpoch.current) return;
      setDecisionError(err instanceof Error ? err.message : "Could not save clinical handoff");
    } finally {
      if (reqEpoch === sessionEpoch.current) {
        setCreatingHandoff(false);
      }
    }
  };

  const handleLoadAddendum = async () => {
    const reqEpoch = sessionEpoch.current;
    const reqPatient = selectedPatientId;
    setLoadingAddendum(true);
    setDecisionError(null);
    try {
      await api.clinicalLoadAddendum(reqPatient);
      if (reqEpoch !== sessionEpoch.current) return;
      await loadForIdentity("clinical", reqPatient, "workspace");
    } catch (err) {
      if (reqEpoch !== sessionEpoch.current) return;
      setDecisionError(err instanceof Error ? err.message : "Could not load signed addendum");
    } finally {
      if (reqEpoch === sessionEpoch.current) {
        setLoadingAddendum(false);
      }
    }
  };

  const handleProposeCorrection = async () => {
    const reqEpoch = sessionEpoch.current;
    const reqPatient = selectedPatientId;
    setProposingCorrection(true);
    setDecisionError(null);
    try {
      await api.clinicalProposeCorrection(reqPatient);
      if (reqEpoch !== sessionEpoch.current) return;
      await loadForIdentity("clinical", reqPatient, "workspace");
    } catch (err) {
      if (reqEpoch !== sessionEpoch.current) return;
      setDecisionError(err instanceof Error ? err.message : "Could not prepare withdrawal");
    } finally {
      if (reqEpoch === sessionEpoch.current) {
        setProposingCorrection(false);
      }
    }
  };

  const handleInspectDecision = async (
    decisionId: string,
    triggerEl: HTMLButtonElement | null
  ) => {
    const reqEpoch = sessionEpoch.current;
    const reqPatient = selectedPatientId;
    const reqSeq = ++replaySeq.current;
    replayAbortRef.current?.abort();
    const controller = new AbortController();
    replayAbortRef.current = controller;

    replayTriggerRef.current = triggerEl;
    setReplayOpen(true);
    setReplayLoading(true);
    setReplayError(null);
    setReplayData(null);
    try {
      const data = await api.decisionReplay(reqPatient, decisionId, controller.signal);
      if (reqEpoch !== sessionEpoch.current || reqSeq !== replaySeq.current) return;
      setReplayData(data);
    } catch (err) {
      if (
        isAbortError(err) ||
        reqEpoch !== sessionEpoch.current ||
        reqSeq !== replaySeq.current
      ) {
        return;
      }
      setReplayError(err instanceof Error ? err.message : "Could not verify historical decision");
    } finally {
      if (reqEpoch === sessionEpoch.current && reqSeq === replaySeq.current) {
        setReplayLoading(false);
      }
    }
  };

  const handleCloseReplay = useCallback(() => {
    replaySeq.current++;
    replayAbortRef.current?.abort();
    setReplayOpen(false);
    setReplayLoading(false);
    setReplayData(null);
    setReplayError(null);
    window.requestAnimationFrame(() => {
      replayTriggerRef.current?.focus();
    });
  }, []);

  const handleRunPharmacyCheck = async () => {
    const reqEpoch = sessionEpoch.current;
    const reqPatient = selectedPatientId;
    const reqSeq = ++pharmacyCheckSeq.current;
    const signal = sessionAbortRef.current?.signal;
    setRunningPharmacy(true);
    setApiError(null);
    try {
      const result = await api.pharmacyReconcile(reqPatient, signal);
      if (reqEpoch !== sessionEpoch.current || reqSeq !== pharmacyCheckSeq.current) return;

      const [ws, audit] = await Promise.all([
        api.pharmacyWorkspace(reqPatient, signal),
        api.auditEvents(reqPatient, signal),
      ]);
      if (reqEpoch !== sessionEpoch.current || reqSeq !== pharmacyCheckSeq.current) return;

      setAuditEvents(audit.events);
      if (!ws.update_pending && result.evaluation.outcome === "source_unavailable") {
        setPharmacyWs({
          ...ws,
          latest_evaluation: result.evaluation,
          meko_trace_ref: result.meko_trace_ref,
        });
      } else {
        setPharmacyWs(ws);
      }
    } catch (err) {
      if (
        isAbortError(err) ||
        reqEpoch !== sessionEpoch.current ||
        reqSeq !== pharmacyCheckSeq.current
      ) {
        return;
      }
      if ((err as { status?: number }).status === 409) {
        await loadForIdentity("pharmacy", reqPatient, "workspace");
        setApiError(
          "Shared history changed while your check was running. Review the refreshed status below."
        );
      } else {
        setApiError(
          "Shared history is unavailable right now. Try checking again when the source responds."
        );
      }
    } finally {
      if (reqEpoch === sessionEpoch.current && reqSeq === pharmacyCheckSeq.current) {
        setRunningPharmacy(false);
      }
    }
  };

  const handlePharmacyRawSource = async () => {
    const reqEpoch = sessionEpoch.current;
    const reqPatient = selectedPatientId;
    const receipt = await api.pharmacyRequestClinicalSource(reqPatient);
    if (reqEpoch !== sessionEpoch.current) return;
    setPharmacyDenial(receipt);
    const audit = await api.auditEvents(reqPatient, sessionAbortRef.current?.signal);
    if (reqEpoch !== sessionEpoch.current) return;
    setAuditEvents(audit.events);
  };

  const handleBillingFetchClaim = async () => {
    const reqEpoch = sessionEpoch.current;
    const reqPatient = selectedPatientId;
    setLoadingClaim(true);
    try {
      const bws = await api.billingWorkspace(reqPatient, sessionAbortRef.current?.signal);
      if (reqEpoch !== sessionEpoch.current) return;
      setBillingWs(bws);
      const audit = await api.auditEvents(reqPatient, sessionAbortRef.current?.signal);
      if (reqEpoch !== sessionEpoch.current) return;
      setAuditEvents(audit.events);
    } catch (err) {
      if (!isAbortError(err) && reqEpoch === sessionEpoch.current) {
        setApiError(err instanceof Error ? err.message : "Could not refresh claim status");
      }
    } finally {
      if (reqEpoch === sessionEpoch.current) {
        setLoadingClaim(false);
      }
    }
  };

  const handleBillingDenyClinical = async () => {
    const reqEpoch = sessionEpoch.current;
    const reqPatient = selectedPatientId;
    setRequestingBillingDenial(true);
    try {
      const receipt = await api.billingRequestClinicalNote(reqPatient);
      if (reqEpoch !== sessionEpoch.current) return;
      setBillingDenial(receipt);
      const audit = await api.auditEvents(reqPatient, sessionAbortRef.current?.signal);
      if (reqEpoch !== sessionEpoch.current) return;
      setAuditEvents(audit.events);
    } finally {
      if (reqEpoch === sessionEpoch.current) {
        setRequestingBillingDenial(false);
      }
    }
  };

  const handleDownloadArtifact = async (
    decisionId: string
  ): Promise<VerifiedArtifactDownload | null> => {
    const reqEpoch = sessionEpoch.current;
    const res = await api.downloadArtifact(
      selectedPatientId,
      decisionId,
      sessionAbortRef.current?.signal
    );
    if (reqEpoch !== sessionEpoch.current) return null;
    return res;
  };

  const handleOpenSource = (doc: ClinicalDocument, triggerEl: HTMLButtonElement | null) => {
    sourceTriggerRef.current = triggerEl;
    setOpenSourceDocId(doc.document_id);
  };

  const handleOpenSourceById = (docId: string, triggerEl: HTMLButtonElement | null) => {
    sourceTriggerRef.current = triggerEl;
    setOpenSourceDocId(docId);
  };

  const prevOpenSourceRef = useRef<string | null>(null);
  useEffect(() => {
    if (prevOpenSourceRef.current && !openSourceDocId && sourceTriggerRef.current) {
      const target = sourceTriggerRef.current;
      target.focus();
      window.setTimeout(() => {
        if (target.isConnected && document.activeElement !== target) {
          target.focus();
        }
      }, 0);
    }
    prevOpenSourceRef.current = openSourceDocId;
  }, [openSourceDocId]);

  const handleCloseSource = useCallback(() => {
    setOpenSourceDocId(null);
  }, []);

  const selectedPatientProfile =
    patients.find((p) => p.patient_id === selectedPatientId) ?? patients[0] ?? null;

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
        activeScreen={activeScreen}
        patients={patients}
        selectedPatientId={selectedPatientId}
        activityCount={auditEvents.length}
        switchingRole={switchingRole}
        resetting={resetting}
        onSelectScreen={handleSelectScreen}
        onSelectPatient={handleSelectPatient}
        onSwitchSession={(u) => handleSwitchSession(u)}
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
        ) : activeScreen === "comparison" ? (
          <AccessComparisonView
            principal={principal}
            mode={health?.mode ?? "fixture"}
            selectedPatient={selectedPatientProfile}
            comparison={comparisonData}
            loading={loadingComparison}
            error={comparisonError}
            onStartPrivilegedComparison={() => handleSwitchSession("demo_comparator", "comparison")}
            onRefreshComparison={() => {
              if (principal) {
                void loadForIdentity(principal.role, selectedPatientId, "comparison");
              }
            }}
            onReturnToRole={(u) => handleSwitchSession(u, "workspace")}
          />
        ) : activeScreen === "timeline" ? (
          <DecisionTimelineView
            principal={principal}
            timeline={timelineData}
            evidenceChecks={evidenceChecks}
            loading={loadingTimeline}
            error={timelineError}
            onInspectDecision={handleInspectDecision}
            onOpenSourceById={principal?.role === "clinical" ? handleOpenSourceById : undefined}
            onDownloadArtifact={
              principal?.role === "clinical" ? handleDownloadArtifact : undefined
            }
            onSwitchRole={(u) => handleSwitchSession(u, "timeline")}
          />
        ) : principal?.role === "clinical" && clinicalWs ? (
          <ClinicalWorkspace
            workspace={clinicalWs}
            extracting={extracting}
            submittingDecision={submittingDecision}
            creatingHandoff={creatingHandoff}
            loadingAddendum={loadingAddendum}
            proposingCorrection={proposingCorrection}
            decisionError={decisionError}
            noPatientAssertionNotice={noPatientAssertionNotice}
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
            onSwitchToPharmacy={() => handleSwitchSession("pharmacist_1", "workspace")}
            onSwitchToBilling={() => handleSwitchSession("billing_1", "workspace")}
            onOpenTimeline={() => handleSelectScreen("timeline")}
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
            patientId={billingWs?.patient_id ?? selectedPatientId}
            patientName={
              billingWs?.patient_name ?? selectedPatientProfile?.full_name ?? "Selected patient"
            }
            claim={billingWs?.claim ?? null}
            billingDecision={billingWs?.latest_decision ?? null}
            dependencyCount={billingWs?.dependency_count ?? 0}
            observedLookupCount={billingWs?.observed_lookup_count ?? 0}
            independentOfClinicalRecords={Boolean(billingWs?.independent_of_clinical_records)}
            loadingClaim={loadingClaim}
            denialReceipt={billingDenial}
            requestingDenial={requestingBillingDenial}
            onFetchClaim={handleBillingFetchClaim}
            onRequestClinicalNote={handleBillingDenyClinical}
            onInspectDecision={handleInspectDecision}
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
      {principal && principal.role !== "demo_coordinator" && (
        <ActivityDrawer
          open={activityOpen}
          events={auditEvents}
          role={principal.role}
          mode={health?.mode ?? "fixture"}
          patientName={selectedPatientProfile?.full_name}
          onClose={() => setActivityOpen(false)}
        />
      )}
    </div>
  );
}
