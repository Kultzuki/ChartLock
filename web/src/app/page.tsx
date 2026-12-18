"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { History, LayoutGrid, LogOut, ShieldCheck, UserCheck, Users } from "lucide-react";
import { Assistant } from "@/components/workspace/Assistant";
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
import { extractKeyVisitPassage, formatRoleLabel } from "@/lib/format";
import { AccessComparisonView } from "@/components/workspace/AccessComparisonView";
import { ActivityDrawer } from "@/components/workspace/ActivityDrawer";
import { LoginScreen } from "@/components/workspace/LoginScreen";
import { BillingAccessPanel } from "@/components/workspace/BillingAccessPanel";
import { ChartHeader } from "@/components/workspace/ChartHeader";
import { ClinicalWorkspace } from "@/components/workspace/ClinicalWorkspace";
import { DecisionTimelineView } from "@/components/workspace/DecisionTimelineView";
import { HistoricalReplayDrawer } from "@/components/workspace/HistoricalReplayDrawer";
import { PharmacyReviewPanel } from "@/components/workspace/PharmacyReviewPanel";
import { SourceNoteDrawer } from "@/components/workspace/SourceNoteDrawer";

function explainFailure(error: unknown, fallback: string) {
  const status = (error as {status?: number} | null)?.status;
  if (status === 401) return "Your sign-in expired. Refresh this page and sign in again.";
  if (status === 403) return "Your role cannot do that for this patient. Check My access or choose another patient.";
  if (status === 409) return "The record changed. Refresh the page and review the latest version before trying again.";
  if (error instanceof TypeError) return "We lost the connection to ChartLock. Check your connection and refresh the page.";
  return fallback;
}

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
                  explainFailure(err, "We couldn’t compare the roles. Open Compare roles again.")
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
                explainFailure(err, "We couldn’t load the history. Open Decisions again.")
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
        setApiError(explainFailure(err, "We couldn’t load this patient’s record. Refresh the page to try again."));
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
          if (status.mode !== "fixture" || !status.test_instance) {
            return;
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
            explainFailure(err, "We couldn’t open ChartLock. Check that the app is running and refresh this page.")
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
        setApiError("Sharing is taking longer than usual. Refresh the page to check delivery.");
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
      setApiError(explainFailure(err, "We couldn’t switch roles. Try signing in again."));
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

  useEffect(() => {
    setExtracting(false);
    setSubmittingDecision(false);
    setCreatingHandoff(false);
    setLoadingAddendum(false);
    setProposingCorrection(false);
    setRunningPharmacy(false);
    setLoadingClaim(false);
    setRequestingBillingDenial(false);
  }, [activeScreen, selectedPatientId, principal?.session_id]);

  useEffect(() => {
    if (!principal || health?.mode === "fixture") return;
    const invalidate = () => {
      sessionEpoch.current++;
      sessionAbortRef.current?.abort();
      replayAbortRef.current?.abort();
      document.body.style.visibility = "hidden";
      window.location.replace("/");
    };
    let current = true;
    const check = async () => {
      if (document.hidden) return;
      try {
        const result = await api.me();
        if (current && result.principal.session_id !== principal.session_id) invalidate();
      } catch { if (current) invalidate(); }
    };
    const channel = new BroadcastChannel("chartlock-session");
    channel.onmessage = invalidate;
    const timer = window.setInterval(check, 30000);
    window.addEventListener("focus", check);
    window.addEventListener("pageshow", check);
    document.addEventListener("visibilitychange", check);
    return () => {
      current = false;
      channel.close();
      window.clearInterval(timer);
      window.removeEventListener("focus", check);
      window.removeEventListener("pageshow", check);
      document.removeEventListener("visibilitychange", check);
    };
  }, [principal, health?.mode]);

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
      setApiError(explainFailure(err, "We couldn’t restart the demo. Refresh the page and try again."));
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
      const msg = explainFailure(err, "We couldn’t compare the notes. Try Compare notes again.");
      if (err instanceof Error && err.message.toLowerCase().includes("family history only")) {
        setNoPatientAssertionNotice("The reaction belongs to a family member. No warning was created for this patient. Check the original note below.");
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
          "The summary changed. Check the latest version before deciding."
        );
      } else {
        setDecisionError(explainFailure(err, "We couldn’t save your choice. Check the latest summary and try again."));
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
      setDecisionError(explainFailure(err, "We couldn’t save the handoff. Check the latest Pharmacy result and try again."));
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
      setDecisionError(explainFailure(err, "We couldn’t load the signed correction. Try again."));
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
      setDecisionError(explainFailure(err, "We couldn’t prepare the correction. Check the latest note and try again."));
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
      setReplayError(explainFailure(err, "We couldn’t check this decision. Close it and try again."));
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
          "The record changed during the check. Review the latest result below."
        );
      } else {
        setApiError(
          "Shared warnings are unavailable. Try checking again in a moment."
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
        setApiError(explainFailure(err, "We couldn’t refresh the claim. Try again."));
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

  // Show the sign-in screen first whenever no authenticated session is active.
  if (!health) return <main role="status" className="p-8">{loading ? "Opening ChartLock…" : "Could not connect to ChartLock. Start the connected API and refresh."}</main>;

  if (health && !principal && !loading) {
    return <LoginScreen mode={health.mode} onSuccess={() => window.location.reload()} />;
  }

  const assistant = principal && principal.role !== "demo_coordinator" && health ? (
    <Assistant
      key={[principal.session_id, selectedPatientId, clinicalWs?.documents.map(d => d.content_sha256).join(),
        clinicalWs?.latest_fact?.status, clinicalWs?.latest_fact?.version, clinicalWs?.current_handoff?.decision_id,
        pharmacyWs?.current_decision?.decision_id, pharmacyWs?.update_pending, billingWs?.claim?.claim_status,
        billingWs?.latest_decision?.decision_id].join("|")}
      role={principal.role}
      session={principal.session_id}
      patient={selectedPatientId}
      fixture={health.mode === "fixture"}
    />
  ) : null;

  const handleSignOut = async () => {
    try {
      await api.logout();
      sessionEpoch.current++;
      sessionAbortRef.current?.abort();
      replayAbortRef.current?.abort();
      clearTransientUiState();
      const channel = new BroadcastChannel("chartlock-session");
      channel.postMessage("signed-out");
      channel.close();
      setPrincipal(null);
      setClinicalWs(null);
      setPharmacyWs(null);
      setBillingWs(null);
      setComparisonData(null);
      setTimelineData(null);
      setEvidenceChecks(null);
      setAuditEvents([]);
      setApiError(null);
    } catch {
      setApiError("Could not sign out. Retry before leaving this device.");
    }
  };

  return (
    <div className="flex min-h-screen bg-[#F7F8F5]">
      {/* Left Sidebar Navigation (Desktop, matching redesigned workspace) */}
      <aside
        aria-label="Primary navigation"
        className="hidden w-[228px] shrink-0 flex-col justify-between border-r border-[#E3E5DF] bg-white lg:sticky lg:top-0 lg:flex lg:h-screen"
      >
        <div>
          <div className="flex h-14 items-center gap-2.5 border-b border-[#EFEFE9] px-5">
            <span
              className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-[#14533C] text-white"
              aria-hidden="true"
            >
              <ShieldCheck className="h-4 w-4" strokeWidth={1.9} />
            </span>
            <span className="text-[15px] font-semibold tracking-[-0.015em] text-[#1E2924]">
              ChartLock
            </span>
          </div>

          <nav className="space-y-1 p-3" aria-label="Workspace sections">
            <button
              type="button"
              disabled={switchingRole}
              onClick={() => handleSelectScreen("workspace")}
              className={`flex w-full items-center gap-2.5 rounded-[10px] px-3 py-2 text-left text-[13.5px] font-medium transition-colors ${
                activeScreen === "workspace"
                  ? "bg-[#EBF4F0] text-[#14533C]"
                  : "text-[#53625A] hover:bg-[#F4F6F4] hover:text-[#1E2924]"
              }`}
            >
              <LayoutGrid className="h-4 w-4 shrink-0" strokeWidth={1.85} />
              <span>Patient Chart</span>
            </button>

            <button
              type="button"
              disabled={switchingRole}
              onClick={() => handleSelectScreen("timeline")}
              className={`flex w-full items-center gap-2.5 rounded-[10px] px-3 py-2 text-left text-[13.5px] font-medium transition-colors ${
                activeScreen === "timeline"
                  ? "bg-[#EBF4F0] text-[#14533C]"
                  : "text-[#53625A] hover:bg-[#F4F6F4] hover:text-[#1E2924]"
              }`}
            >
              <History className="h-4 w-4 shrink-0" strokeWidth={1.85} />
              <span>Decisions</span>
            </button>

            <button
              type="button"
              disabled={switchingRole}
              onClick={() => handleSelectScreen("comparison")}
              className={`flex w-full items-center gap-2.5 rounded-[10px] px-3 py-2 text-left text-[13.5px] font-medium transition-colors ${
                activeScreen === "comparison"
                  ? "bg-[#EBF4F0] text-[#14533C]"
                  : "text-[#53625A] hover:bg-[#F4F6F4] hover:text-[#1E2924]"
              }`}
            >
              {health?.mode === "fixture" ? (
                <Users className="h-4 w-4 shrink-0" strokeWidth={1.85} />
              ) : (
                <UserCheck className="h-4 w-4 shrink-0" strokeWidth={1.85} />
              )}
              <span>{health?.mode === "fixture" ? "Compare roles" : "My Access"}</span>
            </button>

            <button
              type="button"
              onClick={() => setActivityOpen(true)}
              className="flex w-full items-center justify-between gap-2 rounded-[10px] px-3 py-2 text-left text-[13.5px] font-medium text-[#53625A] transition-colors hover:bg-[#F4F6F4] hover:text-[#1E2924]"
            >
              <span className="inline-flex items-center gap-2.5">
                <History className="h-4 w-4 shrink-0" strokeWidth={1.85} />
                <span>Activity</span>
              </span>
              {auditEvents.length > 0 && (
                <span className="inline-flex min-w-[20px] items-center justify-center rounded-full bg-[#EBF4F0] px-1.5 py-0.5 text-[11px] font-semibold tabular-nums text-[#14533C]">
                  {auditEvents.length}
                </span>
              )}
            </button>
          </nav>
        </div>

        {principal && (
          <div className="border-t border-[#EFEFE9] p-3">
            <div className="flex items-center justify-between gap-2 rounded-[10px] px-2 py-1.5">
              <div className="min-w-0">
                <p className="truncate text-[13px] font-semibold text-[#1E2924]">
                  {principal.display_name}
                </p>
                <span className="mt-0.5 inline-block rounded-md bg-[#EBF4F0] px-2 py-0.5 text-[11px] font-medium text-[#14533C]">
                  {formatRoleLabel(principal.role)}
                </span>
              </div>
              <button
                type="button"
                onClick={handleSignOut}
                aria-label="Sign out"
                title="Sign out"
                className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-[#53625A] transition-colors hover:bg-[#FDF2F2] hover:text-[#A63232]"
              >
                <LogOut className="h-4 w-4" strokeWidth={1.85} />
              </button>
            </div>
          </div>
        )}
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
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
        onSignOut={handleSignOut}
      />

      <main className="flex-1 pb-24 lg:pb-12">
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
          <div className="mx-auto grid max-w-[1220px] items-start gap-6 px-4 pt-6 sm:px-6 lg:px-8 xl:grid-cols-[minmax(0,1fr)_340px]">
            <div className="min-w-0">
              <ClinicalWorkspace
                assistant={null}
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
            </div>
            {assistant && <aside className="xl:sticky xl:top-20">{assistant}</aside>}
          </div>
        ) : principal?.role === "pharmacy" ? (
          <div className="mx-auto grid max-w-[1220px] items-start gap-6 px-4 pt-6 sm:px-6 lg:px-8 xl:grid-cols-[minmax(0,1fr)_340px]">
            <div className="min-w-0">
              <PharmacyReviewPanel
                assistant={null}
                workspace={pharmacyWs}
                running={runningPharmacy}
                denialReceipt={pharmacyDenial}
                onRunFreshCheck={handleRunPharmacyCheck}
                onRequestRawSource={handlePharmacyRawSource}
                onInspectDecision={handleInspectDecision}
              />
            </div>
            {assistant && <aside className="xl:sticky xl:top-20">{assistant}</aside>}
          </div>
        ) : principal?.role === "billing" ? (
          <div className="mx-auto grid max-w-[1220px] items-start gap-6 px-4 pt-6 sm:px-6 lg:px-8 xl:grid-cols-[minmax(0,1fr)_340px]">
            <div className="min-w-0">
              <BillingAccessPanel
                assistant={null}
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
            </div>
            {assistant && <aside className="xl:sticky xl:top-20">{assistant}</aside>}
          </div>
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
      {/* Native-style Mobile Bottom Navigation Bar */}
      <nav
        aria-label="Mobile navigation"
        className="fixed inset-x-0 bottom-0 z-40 grid grid-cols-4 border-t border-[#E3E5DF] bg-white/95 px-2 py-1.5 backdrop-blur-sm lg:hidden"
      >
        <button
          type="button"
          disabled={switchingRole}
          onClick={() => handleSelectScreen("workspace")}
          aria-current={activeScreen === "workspace" ? "page" : undefined}
          className={`flex flex-col items-center justify-center gap-0.5 rounded-lg py-1 text-[11px] font-semibold transition-colors ${
            activeScreen === "workspace" ? "text-[#14533C]" : "text-[#6E7D75]"
          }`}
        >
          <LayoutGrid className="h-4.5 w-4.5" strokeWidth={activeScreen === "workspace" ? 2.2 : 1.75} />
          <span>Chart</span>
        </button>

        <button
          type="button"
          disabled={switchingRole}
          onClick={() => handleSelectScreen("timeline")}
          aria-current={activeScreen === "timeline" ? "page" : undefined}
          className={`flex flex-col items-center justify-center gap-0.5 rounded-lg py-1 text-[11px] font-semibold transition-colors ${
            activeScreen === "timeline" ? "text-[#14533C]" : "text-[#6E7D75]"
          }`}
        >
          <History className="h-4.5 w-4.5" strokeWidth={activeScreen === "timeline" ? 2.2 : 1.75} />
          <span>Decisions</span>
        </button>

        <button
          type="button"
          disabled={switchingRole}
          onClick={() => handleSelectScreen("comparison")}
          aria-current={activeScreen === "comparison" ? "page" : undefined}
          className={`flex flex-col items-center justify-center gap-0.5 rounded-lg py-1 text-[11px] font-semibold transition-colors ${
            activeScreen === "comparison" ? "text-[#14533C]" : "text-[#6E7D75]"
          }`}
        >
          {health?.mode === "fixture" ? (
            <Users className="h-4.5 w-4.5" strokeWidth={activeScreen === "comparison" ? 2.2 : 1.75} />
          ) : (
            <UserCheck className="h-4.5 w-4.5" strokeWidth={activeScreen === "comparison" ? 2.2 : 1.75} />
          )}
          <span>{health?.mode === "fixture" ? "Compare" : "Access"}</span>
        </button>

        <button
          type="button"
          onClick={() => setActivityOpen(true)}
          className="relative flex flex-col items-center justify-center gap-0.5 rounded-lg py-1 text-[11px] font-semibold text-[#6E7D75] transition-colors hover:text-[#14533C]"
        >
          <span className="relative inline-flex">
            <History className="h-4.5 w-4.5" strokeWidth={1.75} />
            {auditEvents.length > 0 && (
              <span className="absolute -right-2.5 -top-1 inline-flex min-w-[16px] items-center justify-center rounded-full bg-[#14533C] px-1 text-[9px] font-bold text-white">
                {auditEvents.length}
              </span>
            )}
          </span>
          <span>Activity</span>
        </button>
      </nav>
      </div>
    </div>
  );
}
