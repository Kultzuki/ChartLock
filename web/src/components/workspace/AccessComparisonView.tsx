"use client";

import { useState } from "react";
import {
  CheckCircle2,
  ChevronDown,
  FileText,
  Info,
  Loader2,
  Lock,
  Pill,
  Receipt,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  UserCheck,
  Users,
} from "lucide-react";
import type {
  AccessComparisonView as AccessComparisonData,
  AuthenticatedPrincipal,
  PatientProfile,
  Role,
  RoleComparisonColumn,
  RuntimeMode,
} from "@/lib/types";
import { formatReadableDate, formatReadableTime } from "@/lib/format";

interface AccessComparisonViewProps {
  principal: AuthenticatedPrincipal | null;
  mode: RuntimeMode;
  selectedPatient: PatientProfile | null;
  comparison: AccessComparisonData | null;
  loading: boolean;
  error: string | null;
  onStartPrivilegedComparison: () => void;
  onRefreshComparison: () => void;
  onReturnToRole: (username: string) => void;
}

const ROLE_ICONS: Record<string, typeof FileText> = {
  clinical: FileText,
  pharmacy: Pill,
  billing: Receipt,
};

function getInitials(name: string): string {
  return name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((p) => p[0]?.toUpperCase() ?? "")
    .join("");
}

function RoleColumnCard({
  col,
  className = "",
}: {
  col: RoleComparisonColumn;
  className?: string;
}) {
  const Icon = ROLE_ICONS[col.role] ?? ShieldCheck;
  return (
    <article
      aria-label={`${col.role_label} session comparison`}
      className={`surface-card flex flex-col justify-between gap-4 rounded-xl p-5 ${className}`}
    >
      <div className="space-y-4">
        {/* Role & Distinct Session Header */}
        <div className="flex items-start justify-between gap-2 border-b border-[#EFEFE9] pb-3.5">
          <div className="flex items-center gap-2.5">
            <span
              aria-hidden="true"
              className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-[#E8EFE8] text-[#34594D]"
            >
              <Icon className="h-4 w-4" strokeWidth={1.85} />
            </span>
            <div className="min-w-0">
              <h3 className="text-[16px] font-semibold tracking-[-0.01em] text-[#28352F]">
                {col.role_label}
              </h3>
              <p className="truncate text-[13px] text-[#53625A]">{col.display_name}</p>
            </div>
          </div>
          <span
            title={`Independent server session ${col.session_id}`}
            className="shrink-0 rounded-full bg-[#F1F2EC] px-2.5 py-0.5 font-mono-data text-[11px] font-medium text-[#53625A] ring-1 ring-[#E3E5DF]"
          >
            {col.session_id.slice(0, 8)}
          </span>
        </div>

        {/* Allowed Work */}
        <div className="rounded-[10px] border border-[#B9DFC8] bg-[#EDF7F1] p-3.5">
          <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1">
            <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[12px] font-semibold text-[#1F6E4A]">
              <CheckCircle2 className="h-3.5 w-3.5 shrink-0" strokeWidth={2} />
              What this team can do
            </span>
            <span className="font-mono-data whitespace-nowrap text-[11px] font-semibold text-[#1F6E4A]">
              Allowed ({col.allowed_work.http_status})
            </span>
          </div>
          <p className="mt-1.5 text-[14px] font-semibold leading-snug text-[#28352F]">
            {col.allowed_work.headline}
          </p>
          <p className="mt-1 text-[13px] leading-relaxed text-[#3D5247]">
            {col.allowed_work.detail}
          </p>
        </div>

        {/* Denied Action */}
        <div className="rounded-[10px] border border-[#F0C4C4] bg-[#FDF2F2] p-3.5">
          <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1">
            <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[12px] font-semibold text-[#A63232]">
              <ShieldAlert className="h-3.5 w-3.5 shrink-0" strokeWidth={2} />
              Blocked request
            </span>
            <span className="font-mono-data whitespace-nowrap text-[11px] font-semibold text-[#A63232]">
              Blocked ({col.denied_work.http_status})
            </span>
          </div>
          <p className="mt-1.5 text-[14px] font-semibold leading-snug text-[#28352F]">
            {col.denied_work.headline}
          </p>
          <p className="mt-1 text-[13px] leading-relaxed text-[#6E3434]">
            {col.denied_work.detail}
          </p>
          <div className="mt-2.5 flex flex-wrap gap-2 text-[11px] font-semibold text-[#8A2727]">
            <span className="rounded-md bg-white/80 px-2 py-0.5 tabular-nums ring-1 ring-[#F0C4C4]">
              Clinical reads: {col.denied_work.measured_clinical_reads}
            </span>
            <span className="rounded-md bg-white/80 px-2 py-0.5 tabular-nums ring-1 ring-[#F0C4C4]">
              Meko calls: {col.denied_work.measured_meko_calls}
            </span>
          </div>
        </div>

        {/* Additional Verified Denials (e.g. Billing G03 & G16) */}
        {col.additional_denials.length > 0 && (
          <div className="space-y-2">
            {col.additional_denials.map((extra) => (
              <div
                key={extra.action}
                className="rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] px-3.5 py-2.5"
              >
                <div className="flex items-center justify-between gap-2 text-[12px]">
                  <span className="font-semibold text-[#28352F]">{extra.headline}</span>
                  <span className="shrink-0 font-mono-data text-[11px] font-semibold text-[#A63232]">
                    {extra.http_status}
                  </span>
                </div>
                <p className="mt-0.5 text-[12px] leading-relaxed text-[#53625A]">
                  {extra.detail} ({extra.measured_clinical_reads} clinical reads ·{" "}
                  {extra.measured_meko_calls} Meko calls)
                </p>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Progressive disclosure: Exact session & enforcement proof */}
      <details className="rounded-[10px] border border-[#E3E5DF] bg-[#F7F7F2] p-3 text-[12px] text-[#53625A]">
        <summary className="flex cursor-pointer list-none items-center justify-between font-semibold text-[#34594D]">
          <span>How ChartLock checked access</span>
          <ChevronDown className="h-3.5 w-3.5 shrink-0" strokeWidth={1.8} />
        </summary>
        <dl className="mt-2.5 space-y-1 border-t border-[#E3E5DF] pt-2.5 font-mono-data text-[11px]">
          <div className="break-all">Session ID: {col.session_id}</div>
          <div>Account: {col.principal_id}</div>
          <div>Allowed reads: {col.allowed_work.measured_clinical_reads} clinical · {col.allowed_work.measured_meko_calls} Meko</div>
          <div>Blocked reads: {col.denied_work.measured_clinical_reads} clinical · {col.denied_work.measured_meko_calls} Meko</div>
          <div>Access checked by: {col.denied_work.enforcement_layer}</div>
        </dl>
      </details>
    </article>
  );
}

export function AccessComparisonView({
  principal,
  mode,
  selectedPatient,
  comparison,
  loading,
  error,
  onStartPrivilegedComparison,
  onRefreshComparison,
  onReturnToRole,
}: AccessComparisonViewProps) {
  const [mobileRole, setMobileRole] = useState<Role>("clinical");
  const isCoordinator =
    principal?.role === "demo_coordinator" && Boolean(principal.can_compare_sessions);

  if (mode !== "fixture") {
    if (!principal || principal.role === "demo_coordinator") return null;
    const access = {
      clinical: {
        team: "Doctor",
        view: "Read visit notes, compare allergy reports and review corrections.",
        action: principal.can_approve_disclosure
          ? "You can approve a specific finding for Pharmacy. The full visit notes stay with the clinical team."
          : "You can review findings. Only an authorized reviewer can approve sharing with Pharmacy.",
      },
      pharmacy: {
        team: "Pharmacy",
        view: "Check a proposed medicine against findings the clinical team has approved and shared.",
        action: "You can see the shared finding and the reason for an alert. The original visit notes stay private.",
      },
      billing: {
        team: "Billing",
        view: "Check the claim, see which paperwork is missing and draft a follow-up for the insurer.",
        action: "You can see claim details. Medical notes, medicines and allergy reports stay private.",
      },
    }[principal.role];
    return (
      <section className="mx-auto max-w-[920px] px-4 py-7 sm:px-6 lg:px-8">
        <h1 className="text-2xl font-bold text-[#28352F]">My access · {access.team}</h1>
        <p className="mt-2 text-sm text-[#53625A]">Signed in as {principal.display_name}</p>
        <div className="surface-card mt-6 divide-y divide-[#E3E5DF] rounded-xl px-5">
          {([
            [UserCheck, "What you can do", access.view],
            [Lock, "What stays private", access.action],
            [ShieldCheck, "What the assistant can see", "Ask ChartLock uses only the information available to your role. Asking a question never shares a record with another team."],
          ] as const).map(([Icon, title, text]) => (
            <div key={title} className="flex gap-3 py-5">
              <Icon aria-hidden className="mt-1 size-5 shrink-0 text-[#34594D]" />
              <div><h2 className="font-bold">{title}</h2>
                <p className="mt-1 max-w-[65ch] text-[15px] leading-relaxed text-[#53625A]">{text}</p>
              </div>
            </div>
          ))}
        </div>
      </section>
    );
  }

  // Ordinary sessions NEVER receive privileged multi-role data — show honest authorization gate
  if (!isCoordinator) {
    return (
      <div className="mx-auto max-w-[920px] space-y-6 px-4 py-6 sm:px-6 sm:py-7 lg:px-8">
        <section className="surface-card rounded-xl p-6">
          <div className="flex flex-col gap-5 sm:flex-row sm:items-start sm:justify-between">
            <div className="flex items-start gap-3.5">
              <span
                aria-hidden="true"
                className="mt-0.5 inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-[#E8EFE8] text-[#34594D]"
              >
                <Users className="h-5 w-5" strokeWidth={1.8} />
              </span>
              <div className="max-w-[60ch]">
                <h1 className="text-[22px] font-bold tracking-[-0.02em] text-[#28352F]">
                  Compare Clinical, Pharmacy, and Billing side by side
                </h1>
                <p className="mt-2 text-[14px] leading-relaxed text-[#53625A]">
                  See what each team can read and which requests ChartLock blocks.
                  Starting the comparison signs you out of your current role and opens
                  a read-only demo for {selectedPatient?.full_name ?? "the selected patient"}.
                </p>
              </div>
            </div>
          </div>

          <div className="mt-5 flex flex-wrap items-center gap-3 border-t border-[#EFEFE9] pt-5">
            <button
                type="button"
                disabled={loading}
                onClick={onStartPrivilegedComparison}
                className="inline-flex min-h-[42px] items-center justify-center gap-2 rounded-[10px] bg-[#34594D] px-5 py-2 text-[14px] font-semibold text-white transition-colors hover:bg-[#27453B] disabled:opacity-60"
              >
                {loading ? (
                  <>
                    <Loader2 className="h-4 w-4 animate-spin" strokeWidth={2} />
                    Comparing roles…
                  </>
                ) : (
                  <>
                    <ShieldCheck className="h-4 w-4" strokeWidth={1.85} />
                    Start read-only comparison
                  </>
                )}
            </button>
          </div>
        </section>

        <section className="rounded-xl border border-[#CDDDCF] bg-[#F2F6F2] p-4 text-[13px] leading-relaxed text-[#46564E]">
          <div className="flex items-start gap-2.5">
            <Lock className="mt-0.5 h-4 w-4 shrink-0 text-[#34594D]" strokeWidth={1.85} />
            <p>
              <strong className="font-semibold text-[#28352F]">How privacy works </strong>
              Each team sees only the records it can use. This demo shows the results of three separate sign-ins.
            </p>
          </div>
        </section>
      </div>
    );
  }

  const activeMobileColumn =
    comparison?.columns.find((c) => c.role === mobileRole) ?? comparison?.columns[0] ?? null;

  return (
    <div className="mx-auto max-w-[1080px] space-y-6 px-4 py-6 sm:px-6 sm:py-7 lg:px-8">
      {/* Patient + Privileged Comparison Header */}
      <section
        aria-label="Role comparison"
        className="flex flex-col gap-4 border-b border-[#E3E5DF] pb-5 lg:flex-row lg:items-center lg:justify-between"
      >
        <div className="flex items-center gap-3.5">
          <div
            aria-hidden="true"
            className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-xl border border-[#CDDDCF] bg-[#E8EFE8] text-[14px] font-semibold text-[#34594D]"
          >
            {getInitials(comparison?.patient.full_name ?? selectedPatient?.full_name ?? "PS")}
          </div>
          <div className="min-w-0">
            <h1 className="text-[24px] font-bold leading-tight tracking-[-0.025em] text-[#28352F] sm:text-[26px]">
              Compare roles · {comparison?.patient.full_name ?? selectedPatient?.full_name}
            </h1>
            <p className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[13px] text-[#53625A]">
              <span>
                Patient{" "}
                <span className="tabular-nums font-medium text-[#28352F]">
                  {comparison?.patient.patient_id ?? selectedPatient?.patient_id}
                </span>
              </span>
              <span aria-hidden="true" className="text-[#CBD0C6]">
                ·
              </span>
              <span>
                Born {formatReadableDate(comparison?.patient.dob ?? selectedPatient?.dob ?? "")}
              </span>
              <span aria-hidden="true" className="text-[#CBD0C6]">
                ·
              </span>
              <span className="text-[#6E7D75]">Demo only · View only</span>
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {comparison?.sessions_verified_distinct && (
            <span className="inline-flex items-center gap-1.5 rounded-full bg-[#EDF7F1] px-3 py-1 text-[12px] font-semibold text-[#1F6E4A] ring-1 ring-[#B9DFC8]">
              <ShieldCheck className="h-3.5 w-3.5 shrink-0" strokeWidth={1.9} />
              3 separate sign-ins
            </span>
          )}
          <button
            type="button"
            onClick={onRefreshComparison}
            disabled={loading}
            className="inline-flex min-h-[38px] items-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3.5 py-1.5 text-[13px] font-semibold text-[#28352F] transition-colors hover:border-[#34594D] hover:text-[#34594D] disabled:opacity-60"
          >
            {loading ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={2} />
            ) : (
              <RefreshCw className="h-3.5 w-3.5" strokeWidth={1.85} />
            )}
            Compare again
          </button>
        </div>
      </section>

      {error && (
        <div
          role="alert"
          className="rounded-xl border border-[#F0C4C4] bg-[#FDF2F2] p-4 text-[14px] text-[#A63232]"
        >
          {error}
        </div>
      )}

      {loading && !comparison ? (
        <div className="grid gap-4 lg:grid-cols-3" aria-busy="true">
          {[0, 1, 2].map((idx) => (
            <div
              key={idx}
              className="h-72 animate-pulse rounded-xl border border-[#E3E5DF] bg-white"
            />
          ))}
        </div>
      ) : comparison ? (
        <>
          {/* Mobile Role Selector (One role at a time with identical authorized evidence; single DOM tree) */}
          <div className="lg:hidden">
            <div
              role="tablist"
              aria-label="Select role column"
              className="grid grid-cols-3 rounded-[10px] border border-[#E3E5DF] bg-[#F1F2EC] p-0.5"
            >
              {comparison.columns.map((col) => {
                const active = col.role === (activeMobileColumn?.role ?? "clinical");
                return (
                  <button
                    key={col.role}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    onClick={() => setMobileRole(col.role)}
                    className={`min-h-[38px] rounded-[8px] px-2 py-1.5 text-[13px] font-semibold transition-colors ${
                      active
                        ? "bg-white text-[#28352F] shadow-[0_1px_2px_rgba(40,53,47,0.08)] ring-1 ring-[#DCE0D8]"
                        : "text-[#53625A]"
                    }`}
                  >
                    {col.role_label}
                  </button>
                );
              })}
            </div>
          </div>

          {/* Single Accessible Grid: 1 active column on mobile/tablet, all 3 side by side on desktop */}
          <div className="grid gap-4 lg:grid-cols-3">
            {comparison.columns.map((col) => {
              const isSelectedMobile = col.role === (activeMobileColumn?.role ?? "clinical");
              return (
                <RoleColumnCard
                  key={col.role}
                  col={col}
                  className={isSelectedMobile ? "" : "hidden lg:flex"}
                />
              );
            })}
          </div>

          {/* Patient-Assignment Isolation Check (G09) */}
          <section
            aria-label="Check access to other patients"
            className="surface-card rounded-xl p-5"
          >
            <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
              <div className="flex items-start gap-3">
                <span
                  aria-hidden="true"
                  className={`mt-0.5 inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-lg ${
                    comparison.patient_assignment_check.allowed
                      ? "bg-[#EDF7F1] text-[#1F6E4A]"
                      : "bg-[#FDF2F2] text-[#A63232]"
                  }`}
                >
                  <UserCheck className="h-4 w-4" strokeWidth={1.9} />
                </span>
                <div className="max-w-[66ch]">
                  <div className="flex flex-wrap items-center gap-2">
                    <h2 className="text-[15px] font-semibold text-[#28352F]">
                      Check access to another patient · {comparison.patient_assignment_check.display_name}
                    </h2>
                    <span
                      className={`inline-flex items-center rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${
                        comparison.patient_assignment_check.allowed
                          ? "bg-[#EDF7F1] text-[#1F6E4A] ring-1 ring-[#B9DFC8]"
                          : "bg-[#FDF2F2] text-[#A63232] ring-1 ring-[#F0C4C4]"
                      }`}
                    >
                      Access check ·{" "}
                      {comparison.patient_assignment_check.allowed
                        ? `Assigned (${comparison.patient_assignment_check.http_status})`
                        : `Blocked (${comparison.patient_assignment_check.http_status} · G09)`}
                    </span>
                  </div>
                  <p className="mt-1 text-[13px] font-medium text-[#28352F]">
                    {comparison.patient_assignment_check.headline}
                  </p>
                  <p className="mt-0.5 text-[13px] leading-relaxed text-[#53625A]">
                    {comparison.patient_assignment_check.detail} (
                    <span className="tabular-nums">
                      {comparison.patient_assignment_check.measured_clinical_reads} clinical reads ·{" "}
                      {comparison.patient_assignment_check.measured_meko_calls} Meko calls
                    </span>
                    )
                  </p>
                </div>
              </div>

              <button
                type="button"
                onClick={() => onReturnToRole("clinician_1")}
                className="inline-flex min-h-[38px] shrink-0 items-center justify-center rounded-[10px] border border-[#CBD0C6] bg-white px-3.5 py-1.5 text-[13px] font-semibold text-[#28352F] transition-colors hover:border-[#34594D] hover:text-[#34594D]"
              >
                Back to patient chart
              </button>
            </div>
          </section>

          {/* Honest Solo-Account Enforcement & Timestamp Footer */}
          <footer className="flex items-start gap-2.5 rounded-xl border border-[#CDDDCF] bg-[#F2F6F2] px-4 py-3 text-[12px] leading-relaxed text-[#46564E]">
            <Info className="mt-0.5 h-4 w-4 shrink-0 text-[#34594D]" strokeWidth={1.8} />
            <div>
              <strong className="font-semibold text-[#28352F]">
                ChartLock checked access at{" "}
                {formatReadableTime(comparison.generated_at)}:
              </strong>{" "}
              {comparison.provider_isolation_notice}
            </div>
          </footer>
        </>
      ) : null}
    </div>
  );
}
