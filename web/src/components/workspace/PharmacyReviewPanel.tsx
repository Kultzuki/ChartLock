"use client";

import {
  AlertTriangle,
  ChevronDown,
  Clock,
  History,
  Info,
  Loader2,
  Lock,
  Pill,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import type { PharmacyWorkspaceView, PolicyDenialReceipt } from "@/lib/types";

interface PharmacyReviewPanelProps {
  workspace: PharmacyWorkspaceView | null;
  running: boolean;
  denialReceipt: PolicyDenialReceipt | null;
  onRunFreshCheck: () => void;
  onRequestRawSource: () => void;
  onInspectDecision: (decisionId: string, triggerEl: HTMLButtonElement | null) => void;
}

function getInitials(name: string): string {
  return name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((part) => part[0]?.toUpperCase() ?? "")
    .join("");
}

function getOutcomeDisplay(
  outcome: string,
  patientName: string,
  drugName: string,
  factVerification?: string | null
) {
  if (outcome === "history_unresolved" && factVerification === "entered_in_error") {
    return {
      title: "Earlier report withdrawn · History unresolved",
      subtitle: "The earlier penicillin reaction report was withdrawn as entered in error.",
      summary: `No active patient-attributed reaction report remains in shared care. Withdrawing the earlier report does not establish that ${drugName} is safe or confirm absence of allergy; independent human review remains required.`,
      tone: "amber" as const,
    };
  }
  switch (outcome) {
    case "review_required":
      return {
        title: "Review required",
        subtitle: "Possible conflict found — a doctor and pharmacist must review this medicine.",
        summary: `${drugName} belongs to the penicillin family, and the doctor shared an unconfirmed note about a past rash after penicillin. This warning does not confirm an allergy or prescribe a different medicine.`,
        tone: "amber" as const,
      };
    case "history_unresolved":
      return {
        title: "History unresolved",
        subtitle: "No reaction warnings have been shared yet.",
        summary: `The doctor has not shared any reaction updates for ${patientName} yet. Because information may still be missing, not seeing a warning never means a medicine is automatically safe.`,
        tone: "amber" as const,
      };
    case "source_unavailable":
      return {
        title: "Shared history unavailable",
        subtitle: "Could not reach shared warnings right now.",
        summary:
          "Do not assume this medicine is safe. Try checking again once the connection returns.",
        tone: "crimson" as const,
      };
    case "access_restricted":
      return {
        title: "Access restricted",
        subtitle: `This account cannot view shared records for ${patientName}.`,
        summary: "Only the assigned pharmacy team can check shared updates for this patient.",
        tone: "crimson" as const,
      };
    case "verification_pending":
      return {
        title: "Update pending",
        subtitle: "The earlier reaction report is blocked while a withdrawal finishes verifying.",
        summary:
          "Do not rely on any earlier alert or assume this medicine is safe. Re-check shared history once delivery finishes verifying.",
        tone: "amber" as const,
      };
    case "no_match_in_scope":
      return {
        title: "No matching shared warning",
        subtitle: "None of the shared warnings match this medicine family.",
        summary:
          "Clinical judgment is still required before approving or dispensing any medication.",
        tone: "neutral" as const,
      };
    default:
      return {
        title: "History unresolved",
        subtitle: "No reaction warnings have been shared yet.",
        summary:
          "Absence of a shared note never confirms that a medicine is safe.",
        tone: "amber" as const,
      };
  }
}

export function PharmacyReviewPanel({
  workspace,
  running,
  denialReceipt,
  onRunFreshCheck,
  onRequestRawSource,
  onInspectDecision,
}: PharmacyReviewPanelProps) {
  const evalResult = workspace?.latest_evaluation;
  const updatePending = Boolean(workspace?.update_pending);
  const recheckRequired = Boolean(workspace?.recheck_required);
  const outdatedHistoryDecision = workspace?.latest_outdated_decision ?? null;
  const order = workspace?.proposed_order;
  const patientName = workspace?.patient_name ?? "Selected patient";
  const patientId = workspace?.patient_id ?? "—";
  const drugName = order?.drug_name ?? "this medicine";
  const outcomeInfo = evalResult
    ? getOutcomeDisplay(evalResult.outcome, patientName, drugName, evalResult.fact_verification)
    : null;

  return (
    <div className="mx-auto max-w-[920px] space-y-6 px-4 py-6 sm:px-6 sm:py-7 lg:px-8">
      {/* Structured Patient Identity Header */}
      <section
        aria-label="Patient overview"
        className="space-y-3 border-b border-[#E3E5DF] pb-5"
      >
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex items-center gap-3.5">
            <div
              aria-hidden="true"
              className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-xl border border-[#CDDDCF] bg-[#E8EFE8] text-[14px] font-semibold tracking-tight text-[#34594D]"
            >
              {getInitials(patientName)}
            </div>
            <div>
              <h1 className="text-[26px] font-bold leading-tight tracking-[-0.025em] text-[#28352F] sm:text-[28px]">
                {patientName}
              </h1>
              <p className="mt-0.5 flex flex-wrap items-center gap-x-2 text-[13px] text-[#53625A]">
                <span>
                  Patient{" "}
                  <span className="tabular-nums font-medium text-[#28352F]">
                    {patientId}
                  </span>
                </span>
                <span aria-hidden="true" className="text-[#CBD0C6]">
                  ·
                </span>
                <span>Pharmacy view</span>
                <span aria-hidden="true" className="text-[#CBD0C6]">
                  ·
                </span>
                <span className="text-[#6E7D75]">Demo · Fictional patient</span>
              </p>
            </div>
          </div>
        </div>

        <p className="flex items-start gap-2 rounded-[10px] border border-[#E3E5DF] bg-[#F1F2EC]/70 px-3.5 py-2.5 text-[13px] leading-relaxed text-[#53625A]">
          <Info className="mt-0.5 h-4 w-4 shrink-0 text-[#34594D]" strokeWidth={1.8} />
          <span>
            You are viewing {patientName}’s case as a{" "}
            <strong className="font-semibold text-[#28352F]">hospital pharmacist</strong> checking a
            new prescription. You can only see reaction warnings the doctor explicitly approved to
            share—never {patientName}’s full private visit notes.
          </span>
        </p>
      </section>

      {/* Primary Action Card: Proposed Medicine + Check Shared History */}
      <section
        aria-label="Pharmacy medication check"
        className="surface-card rounded-xl p-5"
      >
        <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
          <div className="flex items-start gap-3.5">
            <span
              className="mt-0.5 inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-[#E8EFE8] text-[#34594D]"
              aria-hidden="true"
            >
              <Pill className="h-4 w-4" strokeWidth={1.85} />
            </span>
            <div>
              <p className="text-[12px] font-medium text-[#6E7D75]">Medicine being ordered</p>
              {order ? (
                <>
                  <h2 className="mt-0.5 text-[18px] font-semibold tracking-[-0.015em] text-[#28352F]">
                    {order.drug_name}
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">{order.dose}</p>
                  <p className="mt-1 text-[13px] text-[#6E7D75]">
                    Check whether {patientName}’s doctor shared any allergy or reaction warnings
                    before reviewing this order.
                  </p>
                </>
              ) : (
                <p className="mt-1 text-[14px] text-[#53625A]">No proposed medicine loaded.</p>
              )}
            </div>
          </div>

          <button
            type="button"
            onClick={onRunFreshCheck}
            disabled={running}
            className="inline-flex min-h-[42px] w-full shrink-0 items-center justify-center gap-2 rounded-[10px] bg-[#34594D] px-4 py-2 text-[14px] font-semibold text-white transition-colors duration-150 hover:bg-[#27453B] disabled:opacity-60 sm:w-auto"
          >
            {running ? (
              <>
                <Loader2 className="h-4 w-4 animate-spin" strokeWidth={2} />
                Checking shared history…
              </>
            ) : (
              <>
                <RefreshCw className="h-4 w-4" strokeWidth={1.85} />
                Check shared history
              </>
            )}
          </button>
        </div>
      </section>

      {/* Shared History Result Card (Active evaluation strictly separated from historical alerts) */}
      <section aria-label="Shared history result" aria-live="polite" className="space-y-4">
        {recheckRequired ? (
          <div className="animate-reveal rounded-xl border border-[#ECD49E] bg-[#FDF8EC] p-5 shadow-[0_1px_2px_rgba(40,53,47,0.04)]">
            <div className="flex items-start gap-3">
              <AlertTriangle className="mt-0.5 h-5 w-5 shrink-0 text-[#9A5B13]" strokeWidth={1.9} />
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <h2 className="text-[18px] font-semibold tracking-[-0.015em] text-[#28352F]">
                    Shared update verified — fresh check required
                  </h2>
                  <span className="inline-flex items-center gap-1 rounded-full bg-[#F8EBCA] px-2.5 py-0.5 text-[11px] font-semibold text-[#9A5B13] ring-1 ring-[#ECD49E]">
                    Re-check needed
                  </span>
                </div>
                <p className="mt-1 text-[14px] font-medium text-[#28352F]">
                  No active evaluation exists for the updated shared record yet.
                </p>
                <p className="mt-1.5 max-w-[62ch] text-[14px] leading-relaxed text-[#53625A]">
                  The earlier reaction alert is now historical because the clinician withdrew the
                  report. Click <strong className="font-semibold text-[#28352F]">Check shared history</strong>{" "}
                  above to run a fresh check on the verified update. Withdrawing a report never
                  establishes that this medicine is safe.
                </p>
              </div>
            </div>
          </div>
        ) : !evalResult ? (
          <div className="rounded-xl border border-[#E3E5DF] bg-white p-5">
            <div className="flex items-start gap-3">
              <Clock className="mt-0.5 h-4 w-4 shrink-0 text-[#34594D]" strokeWidth={1.85} />
              <div>
                <h2 className="text-[16px] font-semibold text-[#28352F]">
                  Ready to check shared warnings
                </h2>
                <p className="mt-1 max-w-[60ch] text-[14px] leading-relaxed text-[#53625A]">
                  Click <strong className="font-medium text-[#28352F]">Check shared history</strong>{" "}
                  above to look up any reaction updates the doctor shared for {patientName}. Not
                  finding a warning never means a medicine is automatically safe.
                </p>
              </div>
            </div>
          </div>
        ) : (
          <div
            className={`animate-reveal rounded-xl border p-5 shadow-[0_1px_2px_rgba(40,53,47,0.04)] ${
              outcomeInfo?.tone === "crimson"
                ? "border-[#F0C4C4] bg-[#FDF2F2]"
                : outcomeInfo?.tone === "amber"
                  ? "border-[#ECD49E] bg-[#FDF8EC]"
                  : "border-[#E3E5DF] bg-white"
            }`}
          >
            <div className="flex items-start gap-3">
              <AlertTriangle
                className={`mt-0.5 h-5 w-5 shrink-0 ${
                  outcomeInfo?.tone === "crimson" ? "text-[#A63232]" : "text-[#9A5B13]"
                }`}
                strokeWidth={1.9}
              />
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <h2 className="text-[18px] font-semibold tracking-[-0.015em] text-[#28352F]">
                    {outcomeInfo?.title}
                  </h2>
                  {updatePending && (
                    <span className="inline-flex items-center gap-1 rounded-full bg-[#F8EBCA] px-2.5 py-0.5 text-[11px] font-semibold text-[#9A5B13] ring-1 ring-[#ECD49E]">
                      <Clock className="h-3 w-3" strokeWidth={1.9} />
                      Blocked until verified
                    </span>
                  )}
                </div>
                <p className="mt-0.5 text-[14px] font-medium text-[#28352F]">
                  {outcomeInfo?.subtitle}
                </p>
                <p className="mt-1.5 max-w-[62ch] text-[14px] leading-relaxed text-[#53625A]">
                  {outcomeInfo?.summary}
                </p>

                {evalResult.outcome === "review_required" && (
                  <div className="mt-4 grid gap-3 sm:grid-cols-2">
                    <div className="rounded-[10px] border border-[#EEDBB0] bg-white p-3.5">
                      <div className="text-[12px] font-medium text-[#6E7D75]">Why it matched</div>
                      <div className="mt-0.5 text-[14px] font-semibold text-[#28352F]">
                        {evalResult.mapped_ingredient
                          ? `${evalResult.mapped_ingredient.charAt(0).toUpperCase() + evalResult.mapped_ingredient.slice(1)} is in the ${evalResult.mapped_class} family`
                          : evalResult.drug_name}
                      </div>
                    </div>
                    <div className="rounded-[10px] border border-[#EEDBB0] bg-white p-3.5">
                      <div className="text-[12px] font-medium text-[#6E7D75]">
                        What the doctor shared
                      </div>
                      <div className="mt-0.5 text-[14px] font-semibold text-[#28352F]">
                        Past rash after penicillin ·{" "}
                        <span className="text-[#9A5B13]">
                          {evalResult.fact_verification === "unconfirmed"
                            ? "not yet confirmed"
                            : evalResult.fact_verification ?? "unconfirmed"}
                        </span>
                      </div>
                    </div>
                  </div>
                )}

                <p className="mt-3.5 text-[13px] text-[#6E7D75]">
                  Human review only — ChartLock never prescribes or clears medication.
                </p>

                <details className="mt-4 rounded-[10px] border border-[#E3E5DF] bg-white p-3.5 text-[13px] text-[#53625A]">
                  <summary className="flex cursor-pointer list-none items-center justify-between font-semibold text-[#34594D]">
                    <span>Supporting rule &amp; receipt details</span>
                    <ChevronDown className="h-4 w-4 shrink-0" strokeWidth={1.8} />
                  </summary>
                  <dl className="mt-3 space-y-2 border-t border-[#EFEFE9] pt-3 text-[12px]">
                    <div className="flex flex-wrap justify-between gap-2">
                      <dt className="text-[#6E7D75]">Safety check used</dt>
                      <dd className="text-[#28352F]">
                        Penicillin family check{" "}
                        <span className="font-mono-data text-[#6E7D75]">
                          ({evalResult.rule_id} v{evalResult.rule_version})
                        </span>
                      </dd>
                    </div>
                    {evalResult.fact_id && (
                      <div className="flex flex-wrap justify-between gap-2">
                        <dt className="text-[#6E7D75]">Shared update ID</dt>
                        <dd className="font-mono-data text-[#28352F]">
                          {evalResult.fact_id} (version {evalResult.fact_version})
                        </dd>
                      </div>
                    )}
                    {evalResult.opaque_receipt && (
                      <div className="flex flex-wrap justify-between gap-2">
                        <dt className="text-[#6E7D75]">Verification receipt</dt>
                        <dd className="font-mono-data text-[#53625A]">
                          {evalResult.opaque_receipt}
                          {evalResult.fact_digest ? ` · ${evalResult.fact_digest.slice(0, 14)}…` : ""}
                        </dd>
                      </div>
                    )}
                    {workspace?.meko_trace_ref && (
                      <div className="flex flex-wrap justify-between gap-2">
                        <dt className="text-[#6E7D75]">Independent check ID</dt>
                        <dd className="truncate font-mono-data text-[#53625A]">
                          {workspace.meko_trace_ref}
                        </dd>
                      </div>
                    )}
                    <div className="border-t border-[#EFEFE9] pt-2 text-[#53625A]">
                      Medical reference: {evalResult.reference_citation}
                    </div>
                  </dl>
                </details>
              </div>
            </div>
          </div>
        )}

        {/* Separated Historical Outdated Alert Panel (never mixed into active evaluation) */}
        {outdatedHistoryDecision && (
          <div
            aria-label="Previous historical alert"
            className="flex flex-col gap-3 rounded-xl border border-[#E3E5DF] bg-[#FAFAF7] p-4 sm:flex-row sm:items-center sm:justify-between"
          >
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <span className="inline-flex items-center gap-1 rounded-full bg-[#F1F2EC] px-2.5 py-0.5 text-[11px] font-semibold text-[#53625A] ring-1 ring-[#CBD0C6]">
                  <History className="h-3 w-3" strokeWidth={1.9} />
                  Historical — Outdated
                </span>
                <span className="text-[13px] font-semibold text-[#28352F]">
                  Earlier Pharmacy alert superseded
                </span>
              </div>
              <p className="mt-1 max-w-[60ch] text-[13px] leading-relaxed text-[#53625A]">
                {outdatedHistoryDecision.outdated_reason ??
                  "An earlier reaction alert was marked outdated after a clinician withdrew the reported reaction."}
              </p>
            </div>
            <button
              type="button"
              onClick={(e) =>
                onInspectDecision(outdatedHistoryDecision.decision_id, e.currentTarget)
              }
              className="inline-flex min-h-[38px] shrink-0 items-center justify-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3.5 py-1.5 text-[12px] font-semibold text-[#28352F] transition-colors hover:border-[#34594D] hover:text-[#34594D]"
            >
              <History className="h-3.5 w-3.5 text-[#34594D]" strokeWidth={1.8} />
              Inspect outdated alert (Historical)
            </button>
          </div>
        )}
      </section>

      {/* Privacy Boundary Check */}
      <section
        aria-label="Pharmacy privacy boundary"
        className="rounded-xl border border-[#CDDDCF] bg-[#F2F6F2] p-5"
      >
        <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
          <div className="max-w-[56ch]">
            <div className="flex items-center gap-2 text-[15px] font-semibold text-[#28352F]">
              <Lock className="h-4 w-4 shrink-0 text-[#34594D]" strokeWidth={1.85} />
              Private doctor notes stay locked
            </div>
            <p className="mt-1 text-[14px] leading-relaxed text-[#46564E]">
              Pharmacists can see approved reaction warnings, but cannot open {patientName}’s full
              hospital visit notes or personal history. Test that privacy lock here.
            </p>
          </div>
          <button
            type="button"
            onClick={onRequestRawSource}
            className="inline-flex min-h-[40px] shrink-0 items-center justify-center rounded-[10px] border border-[#CBD0C6] bg-white px-4 py-2 text-[13px] font-semibold text-[#28352F] transition-colors hover:border-[#34594D] hover:text-[#34594D]"
          >
            Check access
          </button>
        </div>

        {denialReceipt && (
          <div
            role="status"
            className="animate-reveal mt-4 rounded-[10px] border border-[#B9DFC8] bg-white p-4 text-[14px]"
          >
            <div className="flex items-start gap-2.5">
              <ShieldCheck className="mt-0.5 h-5 w-5 shrink-0 text-[#1F6E4A]" strokeWidth={1.85} />
              <div className="min-w-0 flex-1">
                <p className="font-semibold text-[#28352F]">
                  Pharmacy can view shared updates. Full clinical notes are private.
                </p>
                <p className="mt-1 text-[13px] text-[#53625A]">
                  Blocked as expected — ChartLock stopped this request before any doctor note was
                  opened.
                </p>
                <details className="mt-2.5 text-[12px] text-[#6E7D75]">
                  <summary className="cursor-pointer font-medium text-[#34594D]">
                    Proof of block
                  </summary>
                  <dl className="mt-2 space-y-1.5 rounded-lg border border-[#EFEFE9] bg-[#F7F7F2] p-3 text-[12px] text-[#53625A]">
                    <div>
                      <span className="font-medium text-[#28352F]">What happened: </span>
                      Blocked before touching any private hospital note.
                    </div>
                    <div>
                      <span className="font-medium text-[#28352F]">Why: </span>
                      Pharmacy accounts can only read approved shared warnings.
                    </div>
                    <div className="font-mono-data text-[11px] text-[#6E7D75]">
                      Receipt ID: {denialReceipt.denial_id}
                    </div>
                  </dl>
                </details>
              </div>
            </div>
          </div>
        )}
      </section>
    </div>
  );
}
