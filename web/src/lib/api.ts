import type {
  AccessComparisonView,
  AuditEventView,
  AuthenticatedPrincipal,
  BillingClaim,
  BillingWorkspaceView,
  ClinicalDocument,
  ClinicalWorkspaceView,
  DecisionRecord,
  DecisionTimelineView,
  EvidenceChecksView,
  FactVersionRecord,
  HealthStatus,
  HistoricalReplayView,
  MedicationRuleEvaluation,
  PatientProfile,
  PharmacyWorkspaceView,
  PolicyDenialReceipt,
  RuntimeMode,
  VerifiedArtifactDownload,
} from "./types";

export const API_BASE =
  process.env.NEXT_PUBLIC_API_BASE_URL ?? "http://127.0.0.1:18081";

async function apiFetch<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    ...init,
    credentials: "include",
    headers: {
      "Content-Type": "application/json",
      ...(init?.headers ?? {}),
    },
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    const err = new Error(
      (data as { error?: string; reason?: string }).error ??
        (data as { reason?: string }).reason ??
        `HTTP ${res.status}`
    ) as Error & { status?: number; payload?: unknown };
    err.status = res.status;
    err.payload = data;
    throw err;
  }
  return data as T;
}

export interface Draft {
  title: string;
  revision: string;
  provider: string;
  entries: { text: string; source: {label: string; excerpt: string; reference: string} }[];
}

export const api = {
  ask: (patient: string, session: string, question: string, signal: AbortSignal, check_revision?: string) =>
    apiFetch<Draft | {current: boolean}>(`/api/patients/${encodeURIComponent(patient)}/assistant`, {
      method: "POST", cache: "no-store", signal,
      body: JSON.stringify({question, session_id: session, check_revision}),
    }),
  health: () => apiFetch<HealthStatus>("/api/health"),
  login: (username: string, login_key?: string) =>
    apiFetch<{ principal: AuthenticatedPrincipal; mode: RuntimeMode }>(
      "/api/auth/login",
      { method: "POST", body: JSON.stringify({ username, login_key }) }
    ),
  me: () =>
    apiFetch<{ principal: AuthenticatedPrincipal; mode: RuntimeMode }>(
      "/api/auth/me"
    ),
  logout: () => apiFetch<{ logged_out: boolean }>("/api/auth/logout", { method: "POST" }),
  patients: (signal?: AbortSignal) =>
    apiFetch<{ patients: PatientProfile[] }>("/api/patients", { signal }),

  clinicalWorkspace: (patientId: string, signal?: AbortSignal) =>
    apiFetch<ClinicalWorkspaceView>(`/api/clinical/patients/${patientId}/workspace`, { signal }),
  clinicalExtract: (patientId: string) =>
    apiFetch<FactVersionRecord>(`/api/clinical/patients/${patientId}/extract`, {
      method: "POST",
    }),
  clinicalDecision: (
    patientId: string,
    factId: string,
    body: {
      fact_version: number;
      approve: boolean;
      reason?: string;
      expected_review: string;
    }
  ) =>
    apiFetch<{ publication_id: string; status: string }>(
      `/api/clinical/patients/${patientId}/facts/${factId}/decision`,
      { method: "POST", body: JSON.stringify(body) }
    ),
  clinicalLoadAddendum: (patientId: string) =>
    apiFetch<ClinicalDocument>(`/api/clinical/patients/${patientId}/addendum`, {
      method: "POST",
    }),
  clinicalProposeCorrection: (patientId: string) =>
    apiFetch<FactVersionRecord>(`/api/clinical/patients/${patientId}/corrections/propose`, {
      method: "POST",
    }),
  clinicalHandoff: (patientId: string, pharmacyDecisionId?: string) =>
    apiFetch<DecisionRecord>(`/api/clinical/patients/${patientId}/handoff`, {
      method: "POST",
      body: JSON.stringify(
        pharmacyDecisionId ? { pharmacy_decision_id: pharmacyDecisionId } : {}
      ),
    }),

  pharmacyWorkspace: (patientId: string, signal?: AbortSignal) =>
    apiFetch<PharmacyWorkspaceView>(`/api/pharmacy/patients/${patientId}/workspace`, { signal }),
  pharmacyReconcile: (patientId: string, signal?: AbortSignal) =>
    apiFetch<{ evaluation: MedicationRuleEvaluation; meko_trace_ref: string }>(
      `/api/pharmacy/patients/${patientId}/reconcile`,
      { method: "POST", signal }
    ),
  pharmacyRequestClinicalSource: async (patientId: string): Promise<PolicyDenialReceipt> => {
    const res = await fetch(
      `${API_BASE}/api/pharmacy/patients/${patientId}/request-clinical-source`,
      { method: "POST", credentials: "include" }
    );
    return (await res.json()) as PolicyDenialReceipt;
  },

  billingClaimStatus: (patientId: string) =>
    apiFetch<BillingClaim>(`/api/billing/patients/${patientId}/claim-status`),
  billingWorkspace: (patientId: string, signal?: AbortSignal) =>
    apiFetch<BillingWorkspaceView>(`/api/billing/patients/${patientId}/workspace`, { signal }),
  decisionReplay: (patientId: string, decisionId: string, signal?: AbortSignal) =>
    apiFetch<HistoricalReplayView>(
      `/api/patients/${patientId}/decisions/${decisionId}/replay`,
      { signal }
    ),
  downloadArtifact: (patientId: string, decisionId: string, signal?: AbortSignal) =>
    apiFetch<VerifiedArtifactDownload>(
      `/api/patients/${patientId}/artifacts/${decisionId}`,
      { signal }
    ),
  decisionTimeline: (patientId: string, signal?: AbortSignal) =>
    apiFetch<DecisionTimelineView>(`/api/patients/${patientId}/timeline`, { signal }),
  evidenceChecks: (patientId: string, signal?: AbortSignal) =>
    apiFetch<EvidenceChecksView>(`/api/patients/${patientId}/evidence-checks`, { signal }),
  privilegedAccessComparison: (patientId: string, signal?: AbortSignal) =>
    apiFetch<AccessComparisonView>(`/api/demo/access-comparison/${patientId}`, {
      method: "POST",
      headers: { "X-ChartLock-Demo-Comparison": "authorized" },
      signal,
    }),
  billingRequestClinicalNote: async (patientId: string): Promise<PolicyDenialReceipt> => {
    const res = await fetch(
      `${API_BASE}/api/billing/patients/${patientId}/request-clinical-note`,
      { method: "POST", credentials: "include" }
    );
    return (await res.json()) as PolicyDenialReceipt;
  },

  auditEvents: (patientId: string, signal?: AbortSignal) =>
    apiFetch<{ events: AuditEventView[] }>(`/api/audit/patients/${patientId}/events`, { signal }),

  resetFixture: (patientId: string) =>
    apiFetch<{ reset: boolean }>("/api/dev/reset-fixture", {
      method: "POST",
      headers: { "X-ChartLock-Reset": patientId },
    }),
};
