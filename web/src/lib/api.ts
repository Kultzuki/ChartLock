import type {
  AuditEventView,
  AuthenticatedPrincipal,
  BillingClaim,
  BillingWorkspaceView,
  ClinicalDocument,
  ClinicalWorkspaceView,
  DecisionRecord,
  FactVersionRecord,
  HealthStatus,
  HistoricalReplayView,
  MedicationRuleEvaluation,
  PharmacyWorkspaceView,
  PolicyDenialReceipt,
  RuntimeMode,
} from "./types";

export const API_BASE =
  process.env.NEXT_PUBLIC_API_BASE_URL ?? "http://localhost:8080";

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

export const api = {
  health: () => apiFetch<HealthStatus>("/api/health"),
  login: (username: string) =>
    apiFetch<{ principal: AuthenticatedPrincipal; mode: RuntimeMode }>(
      "/api/auth/login",
      { method: "POST", body: JSON.stringify({ username }) }
    ),
  me: () =>
    apiFetch<{ principal: AuthenticatedPrincipal; mode: RuntimeMode }>(
      "/api/auth/me"
    ),
  logout: () => apiFetch<{ logged_out: boolean }>("/api/auth/logout", { method: "POST" }),

  clinicalWorkspace: (patientId = "P-101") =>
    apiFetch<ClinicalWorkspaceView>(`/api/clinical/patients/${patientId}/workspace`),
  clinicalExtract: (patientId = "P-101") =>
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
  clinicalLoadAddendum: (patientId = "P-101") =>
    apiFetch<ClinicalDocument>(`/api/clinical/patients/${patientId}/addendum`, {
      method: "POST",
    }),
  clinicalProposeCorrection: (patientId = "P-101") =>
    apiFetch<FactVersionRecord>(`/api/clinical/patients/${patientId}/corrections/propose`, {
      method: "POST",
    }),
  clinicalHandoff: (patientId = "P-101", pharmacyDecisionId?: string) =>
    apiFetch<DecisionRecord>(`/api/clinical/patients/${patientId}/handoff`, {
      method: "POST",
      body: JSON.stringify(
        pharmacyDecisionId ? { pharmacy_decision_id: pharmacyDecisionId } : {}
      ),
    }),

  pharmacyWorkspace: (patientId = "P-101") =>
    apiFetch<PharmacyWorkspaceView>(`/api/pharmacy/patients/${patientId}/workspace`),
  pharmacyReconcile: (patientId = "P-101") =>
    apiFetch<{ evaluation: MedicationRuleEvaluation; meko_trace_ref: string }>(
      `/api/pharmacy/patients/${patientId}/reconcile`,
      { method: "POST" }
    ),
  pharmacyRequestClinicalSource: async (
    patientId = "P-101"
  ): Promise<PolicyDenialReceipt> => {
    const res = await fetch(
      `${API_BASE}/api/pharmacy/patients/${patientId}/request-clinical-source`,
      { method: "POST", credentials: "include" }
    );
    return (await res.json()) as PolicyDenialReceipt;
  },

  billingClaimStatus: (patientId = "P-101") =>
    apiFetch<BillingClaim>(`/api/billing/patients/${patientId}/claim-status`),
  billingWorkspace: (patientId = "P-101") =>
    apiFetch<BillingWorkspaceView>(`/api/billing/patients/${patientId}/workspace`),
  decisionReplay: (patientId: string, decisionId: string) =>
    apiFetch<HistoricalReplayView>(
      `/api/patients/${patientId}/decisions/${decisionId}/replay`
    ),
  billingRequestClinicalNote: async (
    patientId = "P-101"
  ): Promise<PolicyDenialReceipt> => {
    const res = await fetch(
      `${API_BASE}/api/billing/patients/${patientId}/request-clinical-note`,
      { method: "POST", credentials: "include" }
    );
    return (await res.json()) as PolicyDenialReceipt;
  },

  auditEvents: (patientId = "P-101") =>
    apiFetch<{ events: AuditEventView[] }>(`/api/audit/patients/${patientId}/events`),

  resetFixture: () =>
    apiFetch<{ reset: boolean }>("/api/dev/reset-fixture", { method: "POST", headers: { "X-ChartLock-Reset": "P-101" } }),
};
