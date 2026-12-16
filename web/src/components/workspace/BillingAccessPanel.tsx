"use client";

import {
  CheckCircle2,
  ChevronDown,
  History,
  Info,
  Loader2,
  Lock,
  Receipt,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import type { BillingClaim, DecisionRecord, PolicyDenialReceipt } from "@/lib/types";
import {
  formatAdminField,
  formatClaimStatus,
  formatReadableDate,
  formatReadableTime,
} from "@/lib/format";

interface BillingAccessPanelProps {
  patientId: string;
  patientName: string;
  claim: BillingClaim | null;
  billingDecision: DecisionRecord | null;
  dependencyCount: number;
  observedLookupCount: number;
  independentOfClinicalRecords: boolean;
  loadingClaim: boolean;
  denialReceipt: PolicyDenialReceipt | null;
  requestingDenial: boolean;
  onFetchClaim: () => void;
  onRequestClinicalNote: () => void;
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

export function BillingAccessPanel({
  patientId,
  patientName,
  claim,
  billingDecision,
  dependencyCount,
  observedLookupCount,
  independentOfClinicalRecords,
  loadingClaim,
  denialReceipt,
  requestingDenial,
  onFetchClaim,
  onRequestClinicalNote,
  onInspectDecision,
}: BillingAccessPanelProps) {
  const verifiedAcrossLookups = Boolean(
    billingDecision && billingDecision.status === "current" && observedLookupCount >= 2
  );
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
                  <span className="tabular-nums font-medium text-[#28352F]">{patientId}</span>
                </span>
                <span aria-hidden="true" className="text-[#CBD0C6]">
                  ·
                </span>
                <span>Billing view</span>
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
            You are viewing {patientName}’s case as{" "}
            <strong className="font-semibold text-[#28352F]">hospital billing staff</strong>{" "}
            handling insurance paperwork. You can check claim status and missing forms, while all
            medical records and doctor notes remain completely off-limits.
          </span>
        </p>
      </section>

      {/* Primary Claim Card */}
      <section aria-label="Administrative claim status" className="surface-card rounded-xl p-5">
        <div className="flex flex-col gap-4 border-b border-[#EFEFE9] pb-4 sm:flex-row sm:items-center sm:justify-between">
          <div className="flex items-start gap-3.5">
            <span
              className="mt-0.5 inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-[#E8EFE8] text-[#34594D]"
              aria-hidden="true"
            >
              <Receipt className="h-4 w-4" strokeWidth={1.85} />
            </span>
            <div>
              <div className="flex flex-wrap items-center gap-2">
                <p className="text-[12px] font-medium text-[#6E7D75]">Insurance claim</p>
                {billingDecision && billingDecision.status === "current" && (
                  <span className="inline-flex items-center gap-1 rounded-full bg-[#EDF7F1] px-2.5 py-0.5 text-[11px] font-semibold text-[#1F6E4A] ring-1 ring-[#B9DFC8]">
                    <CheckCircle2 className="h-3 w-3" strokeWidth={1.9} />
                    {independentOfClinicalRecords
                      ? "Current · Independent"
                      : `Status: ${billingDecision.status}`}
                  </span>
                )}
                {verifiedAcrossLookups && (
                  <span className="inline-flex items-center gap-1 rounded-full bg-[#E8EFE8] px-2.5 py-0.5 text-[11px] font-semibold text-[#34594D] ring-1 ring-[#CDDDCF]">
                    Same record verified ({observedLookupCount} checks)
                  </span>
                )}
              </div>
              <h2 className="mt-0.5 text-[18px] font-semibold tracking-[-0.015em] text-[#28352F]">
                {claim ? `Claim ${claim.claim_id}` : "Claim status"}
              </h2>
              <p className="mt-0.5 text-[13px] text-[#6E7D75]">
                Shows billing status and missing paperwork only ({dependencyCount} clinical
                dependencies stored).
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={onFetchClaim}
            disabled={loadingClaim}
            className="inline-flex min-h-[42px] w-full shrink-0 items-center justify-center gap-2 rounded-[10px] bg-[#34594D] px-4 py-2 text-[14px] font-semibold text-white transition-colors hover:bg-[#27453B] disabled:opacity-60 sm:w-auto"
          >
            {loadingClaim ? (
              <>
                <Loader2 className="h-4 w-4 animate-spin" strokeWidth={2} />
                Checking claim…
              </>
            ) : (
              <>
                <RefreshCw className="h-4 w-4" strokeWidth={1.85} />
                Refresh claim
              </>
            )}
          </button>
        </div>

        {claim ? (
          <div className="mt-4 space-y-3.5">
            <div className="grid gap-3 sm:grid-cols-3">
              <div className="rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] p-3.5">
                <div className="text-[12px] font-medium text-[#6E7D75]">Claim status</div>
                <div className="mt-1 inline-flex items-center gap-1.5 text-[14px] font-semibold text-[#1F6E4A]">
                  <CheckCircle2 className="h-4 w-4 shrink-0" strokeWidth={1.85} />
                  {formatClaimStatus(claim.claim_status)}
                </div>
                <p className="mt-0.5 text-[12px] text-[#6E7D75]">Waiting on insurance review</p>
              </div>
              <div className="rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] p-3.5">
                <div className="text-[12px] font-medium text-[#6E7D75]">Hospital visit date</div>
                <div className="mt-1 tabular-nums text-[14px] font-semibold text-[#28352F]">
                  {formatReadableDate(claim.encounter_date)}
                </div>
                <p className="mt-0.5 text-[12px] text-[#6E7D75]">Date of billed visit</p>
              </div>
              <div className="rounded-[10px] border border-[#ECD49E] bg-[#FDF8EC] p-3.5">
                <div className="text-[12px] font-medium text-[#9A5B13]">Paperwork still needed</div>
                <div className="mt-1 text-[13px] font-semibold text-[#9A5B13]">
                  {claim.missing_admin_fields.length > 0
                    ? claim.missing_admin_fields.map(formatAdminField).join(", ")
                    : "None"}
                </div>
                <p className="mt-0.5 text-[12px] text-[#9A5B13]/80">Required to process claim</p>
              </div>
            </div>

            <div className="rounded-[10px] border border-[#E3E5DF] bg-[#F7F7F2] px-4 py-3 text-[13px] leading-relaxed text-[#53625A]">
              <span className="font-semibold text-[#28352F]">Billing note: </span>
              {claim.administrative_note}
            </div>

            {billingDecision && (
              <div className="space-y-2.5">
                {verifiedAcrossLookups && (
                  <p className="rounded-[10px] border border-[#B9DFC8] bg-[#EDF7F1] px-3.5 py-2.5 text-[13px] text-[#1F6E4A]">
                    <strong className="font-semibold">Claim record unchanged: </strong>
                    Verified across {observedLookupCount} independent Billing checks — exact same
                    claim decision record (
                    <span className="font-mono-data text-[12px]">
                      {billingDecision.decision_id}
                    </span>
                    ) remains <span className="font-semibold">{billingDecision.status}</span> with{" "}
                    {dependencyCount} clinical dependencies.
                  </p>
                )}

                <details className="rounded-[10px] border border-[#E3E5DF] bg-[#FAFAF7] p-3 text-[12px] text-[#6E7D75]">
                  <summary className="flex cursor-pointer list-none items-center justify-between font-medium text-[#34594D]">
                    <span>Independent claim record details</span>
                    <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.8} />
                  </summary>
                  <div className="mt-2 flex flex-col gap-3 border-t border-[#EFEFE9] pt-2 sm:flex-row sm:items-end sm:justify-between">
                    <dl className="space-y-1 font-mono-data text-[11px] text-[#53625A]">
                      <div>Record ID: {billingDecision.decision_id}</div>
                      <div>Status: {billingDecision.status}</div>
                      <div>Clinical dependencies: {dependencyCount}</div>
                      <div>
                        Recorded: {formatReadableDate(billingDecision.created_at)} at{" "}
                        {formatReadableTime(billingDecision.created_at)}
                      </div>
                      <div>
                        Rule: {billingDecision.rule_id} v{billingDecision.rule_version}
                      </div>
                    </dl>
                    <button
                      type="button"
                      onClick={(e) =>
                        onInspectDecision(billingDecision.decision_id, e.currentTarget)
                      }
                      className="inline-flex min-h-[34px] shrink-0 items-center justify-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3 py-1 text-[12px] font-semibold text-[#28352F] transition-colors hover:border-[#34594D] hover:text-[#34594D]"
                    >
                      <History className="h-3.5 w-3.5 text-[#34594D]" strokeWidth={1.8} />
                      Inspect claim record
                    </button>
                  </div>
                </details>
              </div>
            )}
          </div>
        ) : (
          <p className="mt-4 text-[14px] text-[#53625A]">
            Click Refresh claim to load {patientName}’s insurance claim details.
          </p>
        )}
      </section>

      {/* Privacy Boundary Card */}
      <section
        aria-label="Clinical access boundary"
        className="rounded-xl border border-[#CDDDCF] bg-[#F2F6F2] p-5"
      >
        <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
          <div className="max-w-[56ch]">
            <div className="flex items-center gap-2 text-[15px] font-semibold text-[#28352F]">
              <Lock className="h-4 w-4 shrink-0 text-[#34594D]" strokeWidth={1.85} />
              Medical notes are locked for Billing
            </div>
            <p className="mt-1 text-[14px] leading-relaxed text-[#46564E]">
              Billing staff only need insurance details—never private health records. Click{" "}
              <strong className="font-semibold text-[#28352F]">Check access</strong> to test what
              happens if Billing tries to open {patientName}’s emergency room note.
            </p>
          </div>

          <button
            type="button"
            onClick={onRequestClinicalNote}
            disabled={requestingDenial}
            className="inline-flex min-h-[40px] w-full shrink-0 items-center justify-center gap-2 rounded-[10px] border border-[#CBD0C6] bg-white px-4 py-2 text-[13px] font-semibold text-[#28352F] transition-colors hover:border-[#34594D] hover:text-[#34594D] disabled:opacity-60 sm:w-auto"
          >
            {requestingDenial ? (
              <>
                <Loader2 className="h-4 w-4 animate-spin" strokeWidth={2} />
                Checking access…
              </>
            ) : (
              "Check access"
            )}
          </button>
        </div>

        {denialReceipt && (
          <div
            role="status"
            className="animate-reveal mt-4 rounded-[10px] border border-[#B9DFC8] bg-white p-4 text-[14px]"
          >
            <div className="flex items-start gap-3">
              <ShieldCheck className="mt-0.5 h-5 w-5 shrink-0 text-[#1F6E4A]" strokeWidth={1.9} />
              <div className="min-w-0 flex-1">
                <p className="font-semibold text-[#28352F]">
                  Billing can view the claim. Clinical notes are private.
                </p>
                <p className="mt-1 text-[13px] leading-relaxed text-[#53625A]">
                  Blocked as expected — ChartLock stopped this request immediately before any
                  medical record was opened.
                </p>

                <details className="mt-2.5 text-[12px] text-[#6E7D75]">
                  <summary className="inline-flex cursor-pointer list-none items-center gap-1 font-medium text-[#34594D]">
                    <span>Proof of block</span>
                    <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.8} />
                  </summary>
                  <dl className="mt-2 space-y-1.5 rounded-lg border border-[#EFEFE9] bg-[#F7F7F2] p-3 text-[12px] text-[#53625A]">
                    <div>
                      <span className="font-medium text-[#28352F]">What happened: </span>
                      Request stopped before touching any clinical record.
                    </div>
                    <div>
                      <span className="font-medium text-[#28352F]">Privacy rule: </span>
                      Billing accounts have zero permission to view clinical or shared medical
                      notes.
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
