"use client";

import { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  ChevronDown,
  Clock,
  FileCheck2,
  FileText,
  GitCompareArrows,
  History,
  Loader2,
  Lock,
  Pill,
  RefreshCw,
  Send,
  ShieldCheck,
  XCircle,
} from "lucide-react";
import type {
  ClinicalDocument,
  ClinicalWorkspaceView,
  ProgressEvent,
} from "@/lib/types";
import {
  extractKeyVisitPassage,
  formatReadableDate,
  formatReadableTime,
  formatVisitKind,
} from "@/lib/format";
import { WhatChangedCard } from "./WhatChangedCard";

interface ClinicalWorkspaceProps {
  assistant: React.ReactNode;
  workspace: ClinicalWorkspaceView;
  extracting: boolean;
  submittingDecision: boolean;
  creatingHandoff: boolean;
  loadingAddendum: boolean;
  proposingCorrection: boolean;
  decisionError: string | null;
  noPatientAssertionNotice?: string | null;
  progressEvents: ProgressEvent[];
  onRunExtraction: () => void;
  onApprove: () => void;
  onReject: () => void;
  onCreateHandoff: () => void;
  onLoadAddendum: () => void;
  onProposeCorrection: () => void;
  onOpenSource: (doc: ClinicalDocument, triggerEl: HTMLButtonElement | null) => void;
  onOpenActivity: () => void;
  onInspectDecision: (decisionId: string, triggerEl: HTMLButtonElement | null) => void;
  onSwitchToPharmacy?: () => void;
  onSwitchToBilling?: () => void;
  onOpenTimeline?: () => void;
}

function getInitials(name: string): string {
  return name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((part) => part[0]?.toUpperCase() ?? "")
    .join("");
}

function getSharingBadge(status: string | undefined, isWithdrawal = false) {
  if (isWithdrawal) {
    switch (status) {
      case "pending_review":
        return {
          label: "Awaiting review",
          classes: "bg-[#FDF8EC] text-[#9A5B13] ring-1 ring-[#ECD49E]",
          icon: AlertTriangle,
        };
      case "approved_queued":
      case "publishing":
      case "ambiguous_reconciling":
        return {
          label: "Update pending",
          classes: "bg-[#FDF8EC] text-[#9A5B13] ring-1 ring-[#ECD49E]",
          icon: Clock,
        };
      case "published_verified":
        return {
          label: "Earlier report removed",
          classes: "bg-[#EDF7F1] text-[#1F6E4A] ring-1 ring-[#B9DFC8]",
          icon: CheckCircle2,
        };
      case "rejected":
        return {
          label: "Earlier report kept",
          classes: "bg-[#F1F2EC] text-[#53625A] ring-1 ring-[#CBD0C6]",
          icon: XCircle,
        };
      case "verification_failed":
        return {
          label: "Update on hold",
          classes: "bg-[#FDF2F2] text-[#A63232] ring-1 ring-[#F0C4C4]",
          icon: AlertTriangle,
        };
    }
  }
  switch (status) {
    case "pending_review":
      return {
        label: "Ready to review",
        classes: "bg-[#FDF8EC] text-[#9A5B13] ring-1 ring-[#ECD49E]",
        icon: AlertTriangle,
      };
    case "approved_queued":
    case "publishing":
      return {
        label: "Sending to Pharmacy",
        classes: "bg-[#E8EFE8] text-[#34594D] ring-1 ring-[#CDDDCF]",
        icon: Clock,
      };
    case "ambiguous_reconciling":
      return {
        label: "Checking delivery",
        classes: "bg-[#FDF8EC] text-[#9A5B13] ring-1 ring-[#ECD49E]",
        icon: Clock,
      };
    case "published_verified":
      return {
        label: "Shared with Pharmacy",
        classes: "bg-[#EDF7F1] text-[#1F6E4A] ring-1 ring-[#B9DFC8]",
        icon: CheckCircle2,
      };
    case "rejected":
      return {
        label: "Sharing declined",
        classes: "bg-[#FDF2F2] text-[#A63232] ring-1 ring-[#F0C4C4]",
        icon: XCircle,
      };
    case "stale_source_changed":
      return {
        label: "Record changed",
        classes: "bg-[#FDF8EC] text-[#9A5B13] ring-1 ring-[#ECD49E]",
        icon: AlertTriangle,
      };
    case "verification_failed":
      return {
        label: "Sharing on hold",
        classes: "bg-[#FDF2F2] text-[#A63232] ring-1 ring-[#F0C4C4]",
        icon: AlertTriangle,
      };
    default:
      return {
        label: "Not shared yet",
        classes: "bg-[#F1F2EC] text-[#53625A] ring-1 ring-[#E3E5DF]",
        icon: Lock,
      };
  }
}

export function ClinicalWorkspace({
  assistant,
  workspace,
  extracting,
  submittingDecision,
  creatingHandoff,
  loadingAddendum,
  proposingCorrection,
  decisionError,
  noPatientAssertionNotice,
  progressEvents,
  onRunExtraction,
  onApprove,
  onReject,
  onCreateHandoff,
  onLoadAddendum,
  onProposeCorrection,
  onOpenSource,
  onOpenActivity,
  onInspectDecision,
  onSwitchToPharmacy,
  onSwitchToBilling,
  onOpenTimeline,
}: ClinicalWorkspaceProps) {
  const {
    documents,
    proposed_order: proposedOrder,
    latest_fact: latestFact,
    outbox,
    addendum_loaded: addendumLoaded,
    current_pharmacy_decision: currentPharmacyDecision,
    current_handoff: currentHandoff,
    what_changed: whatChanged,
  } = workspace;

  const [reviewOpen, setReviewOpen] = useState(false);
  const reviewSectionRef = useRef<HTMLElement>(null);

  const factStatus = latestFact?.status;
  const isWithdrawal = Boolean(latestFact?.is_withdrawal);
  const canDecide = factStatus === "pending_review";
  const isPublished = factStatus === "published_verified";
  const isWaiting = factStatus === "approved_queued" || factStatus === "publishing";
  const isUncertain = factStatus === "ambiguous_reconciling";
  const isFailed = factStatus === "verification_failed";
  const isRejected = factStatus === "rejected";
  const isStale = factStatus === "stale_source_changed";

  useEffect(() => {
    if (!latestFact) {
      setReviewOpen(false);
    } else if (isWaiting || isUncertain || isFailed || isPublished || (isWithdrawal && canDecide)) {
      setReviewOpen(true);
    }
  }, [latestFact, isWaiting, isUncertain, isFailed, isPublished, isWithdrawal, canDecide]);

  const handleOpenReview = () => {
    setReviewOpen(true);
    window.setTimeout(() => {
      reviewSectionRef.current?.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }, 60);
  };

  const badge = getSharingBadge(factStatus, isWithdrawal);
  const BadgeIcon = badge.icon;

  const sortedDocs = [...documents].sort((a, b) => a.observed_on.localeCompare(b.observed_on));
  const earlierDoc = sortedDocs[0] ?? null;
  const laterDoc = sortedDocs[1] ?? null;
  const addendumDoc = sortedDocs.find((d) => d.doc_type === "signed_addendum") ?? null;

  const pharmacyAlert = currentPharmacyDecision;
  const handoffRecord = currentHandoff;
  const handoffNoteText =
    handoffRecord && typeof handoffRecord.receipt_json?.note === "string"
      ? handoffRecord.receipt_json.note
      : null;

  const hasActiveV1 = Boolean(
    workspace.fact_versions?.some((f) => !f.is_withdrawal && f.status === "published_verified")
  );
  const canLoadAddendum = workspace.supports_addendum && hasActiveV1 && !addendumLoaded && !isWithdrawal;
  const canProposeWithdrawal =
    workspace.supports_addendum &&
    hasActiveV1 &&
    addendumLoaded &&
    (!isWithdrawal || isRejected || isStale);

  const substanceCap = latestFact
    ? latestFact.substance.charAt(0).toUpperCase() + latestFact.substance.slice(1)
    : "";
  const manifestationLower = latestFact ? latestFact.manifestation.toLowerCase() : "";
  const isUnconfirmed = latestFact?.verification === "unconfirmed";

  return (
    <div className="mx-auto max-w-[1000px] space-y-6 px-4 py-6 sm:px-6 sm:py-7 lg:px-8">
      {/* Structured Patient Identity Header */}
      <section
        aria-label="Patient overview"
        className="flex flex-col gap-4 border-b border-[#E3E5DF] pb-5 sm:flex-row sm:items-center sm:justify-between"
      >
        <div className="flex items-center gap-3.5">
          <div
            aria-hidden="true"
            className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-xl border border-[#CDDDCF] bg-[#E8EFE8] text-[14px] font-semibold tracking-tight text-[#34594D]"
          >
            {getInitials(workspace.patient_name)}
          </div>
          <div className="min-w-0">
            <h1 className="text-[26px] font-bold leading-tight tracking-[-0.025em] text-[#28352F] sm:text-[28px]">
              {workspace.patient_name}
            </h1>
            <p className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[13px] text-[#53625A]">
              <span>
                Patient{" "}
                <span className="tabular-nums font-medium text-[#28352F]">
                  {workspace.patient_id}
                </span>
              </span>
              <span aria-hidden="true" className="text-[#CBD0C6]">
                ·
              </span>
              <span>Born {formatReadableDate(workspace.dob)}</span>
              <span aria-hidden="true" className="text-[#CBD0C6]">
                ·
              </span>
              <span className="text-[#6E7D75]">Demo · Fictional patient</span>
              {workspace.mode === "fixture" && (
                <>
                  <span aria-hidden="true" className="text-[#CBD0C6]">
                    ·
                  </span>
                  <span className="text-[#6E7D75]">Sample results</span>
                </>
              )}
            </p>
          </div>
        </div>

        <div className="flex shrink-0 items-center">
          <span
            className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-[12px] font-semibold ${badge.classes}`}
          >
            <BadgeIcon className="h-3.5 w-3.5 shrink-0" strokeWidth={1.85} />
            {badge.label}
          </span>
        </div>
      </section>

      {assistant}

      {/* Family-History-Only Notice (e.g. P-102 control — never converts family history to patient allergy) */}
      {noPatientAssertionNotice && (
        <div
          role="status"
          className="animate-reveal flex items-start gap-3 rounded-xl border border-[#B9DFC8] bg-[#EDF7F1] px-4 py-3.5 text-[14px] text-[#1F6E4A]"
        >
          <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0" strokeWidth={1.9} />
          <div>
            <p className="font-semibold text-[#28352F]">
              The reaction was reported for a family member
            </p>
            <p className="mt-0.5 text-[13px] leading-relaxed text-[#3D5247]">
              {noPatientAssertionNotice}
            </p>
          </div>
        </div>
      )}

      {/* Decision Error Banner (409 conflict or network issue) */}
      {decisionError && (
        <div
          role="alert"
          className="animate-reveal flex items-start gap-3 rounded-xl border border-[#F0C4C4] bg-[#FDF2F2] px-4 py-3.5 text-[14px] text-[#A63232]"
        >
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" strokeWidth={1.9} />
          <div>
            <p className="font-semibold">Check the latest details</p>
            <p className="mt-0.5 text-[13px] leading-relaxed">{decisionError}</p>
          </div>
        </div>
      )}

      {/* Compact, Purposeful Active Decision Card */}
      <section
        aria-label="Current task"
        aria-live="polite"
        className={`rounded-xl border px-5 py-4 shadow-[0_1px_2px_rgba(40,53,47,0.04)] transition-colors duration-200 ${
          canDecide || isUncertain || isStale
            ? "border-[#ECD49E] bg-[#FDF8EC]"
            : isPublished
              ? "border-[#B9DFC8] bg-[#EDF7F1]"
              : isFailed || isRejected
                ? "border-[#F0C4C4] bg-[#FDF2F2]"
                : "border-[#CDDDCF] bg-[#F2F6F2]"
        }`}
      >
        <div className="flex flex-col gap-4 lg:flex-row lg:items-center lg:justify-between">
          <div className="flex min-w-0 items-start gap-3.5">
            <span
              aria-hidden="true"
              className={`mt-0.5 inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-lg ${
                canDecide || isUncertain || isStale
                  ? "bg-[#F8EBCA] text-[#9A5B13]"
                  : isPublished
                    ? "bg-[#D5EEDF] text-[#1F6E4A]"
                    : isFailed || isRejected
                      ? "bg-[#FADCDC] text-[#A63232]"
                      : "bg-[#E2ECE2] text-[#34594D]"
              }`}
            >
              {extracting || isWaiting ? (
                <Loader2 className="h-4 w-4 animate-spin" strokeWidth={2} />
              ) : isPublished ? (
                <CheckCircle2 className="h-4 w-4" strokeWidth={1.9} />
              ) : isRejected ? (
                <XCircle className="h-4 w-4" strokeWidth={1.9} />
              ) : canDecide || isStale || isFailed ? (
                <AlertTriangle className="h-4 w-4" strokeWidth={1.9} />
              ) : isUncertain ? (
                <Clock className="h-4 w-4" strokeWidth={1.9} />
              ) : (
                <GitCompareArrows className="h-4 w-4" strokeWidth={1.9} />
              )}
            </span>

            <div className="min-w-0 max-w-[60ch]">
              {extracting ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    Checking both notes…
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    Comparing {workspace.patient_name}’s visit notes and checking the original wording.
                  </p>
                </>
              ) : !latestFact ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    Two visit notes are ready to compare
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    Choose Compare notes to see whether the two visits describe different reactions to medicine.
                  </p>
                </>
              ) : canDecide && isWithdrawal ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    A signed note corrects the earlier report.
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    Review the correction below. If you approve it, Pharmacy will see that the earlier report was wrong. Family details and the signature stay private.
                  </p>
                </>
              ) : canDecide ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    The notes disagree about a possible reaction.
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    One visit reports no known drug allergies. A later note mentions a{" "}
                    {manifestationLower} after {latestFact.substance.toLowerCase()}.{" "}
                    {isUnconfirmed ? "The cause is unconfirmed." : "Check the details against the original notes."}
                  </p>
                </>
              ) : (isWaiting || isUncertain) && isWithdrawal ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    The earlier report is blocked while Pharmacy gets the correction.
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    Alerts and handoff notes based on that report are now out of date. Wait for delivery before asking Pharmacy to check again.
                  </p>
                </>
              ) : isWaiting ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    Approved. Sending the summary to Pharmacy.
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    You don’t need to send it again. This page updates when delivery is confirmed.
                  </p>
                </>
              ) : isUncertain ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    We’re checking whether Pharmacy received the update.
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    Please wait. Pharmacy can use the update once delivery is confirmed.
                  </p>
                </>
              ) : isFailed ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    We couldn’t confirm delivery.
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    Sharing is on hold. Check Activity before trying again.
                  </p>
                </>
              ) : isPublished && isWithdrawal ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    Pharmacy can no longer use the earlier report
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    Receipt{" "}
                    <span className="font-mono-data font-medium text-[#28352F]">
                      {latestFact.receipt}
                    </span>
                    {latestFact.updated_at && (
                      <> · Confirmed at {formatReadableTime(latestFact.updated_at)}</>
                    )}
                    . Removing a report does not prove the medicine is safe.
                  </p>
                </>
              ) : isPublished ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    Shared with Pharmacy
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    Receipt{" "}
                    <span className="font-mono-data font-medium text-[#28352F]">
                      {latestFact.receipt}
                    </span>
                    {latestFact.updated_at && (
                      <> · Confirmed at {formatReadableTime(latestFact.updated_at)}</>
                    )}
                    . Pharmacy received the report. The reaction still needs medical review.
                  </p>
                </>
              ) : isRejected && isWithdrawal ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    You chose to keep the earlier report
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    Pharmacy can still see the original report. Decisions based on it remain in place.
                  </p>
                </>
              ) : isRejected ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    You declined to share this update
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    Nothing was sent to Pharmacy. The full visit notes stay private in the clinical
                    record.
                  </p>
                </>
              ) : isStale ? (
                <>
                  <h2 className="text-[17px] font-semibold tracking-[-0.01em] text-[#28352F]">
                    The record changed. Check the new version.
                  </h2>
                  <p className="mt-0.5 text-[14px] text-[#53625A]">
                    Compare the updated notes before choosing what to share.
                  </p>
                </>
              ) : null}
            </div>
          </div>

          {/* Dominant Next Action */}
          <div className="flex shrink-0 flex-wrap items-center gap-2">
            {(!latestFact || extracting) && (
              <button
                type="button"
                onClick={onRunExtraction}
                disabled={extracting}
                className="inline-flex min-h-[42px] w-full items-center justify-center gap-2 rounded-[10px] bg-[#34594D] px-4 py-2 text-[14px] font-semibold text-white transition-colors duration-150 hover:bg-[#27453B] disabled:opacity-60 sm:w-auto"
              >
                {extracting ? (
                  <>
                    <Loader2 className="h-4 w-4 animate-spin" strokeWidth={2} />
                    Checking both notes…
                  </>
                ) : (
                  <>
                    Compare notes
                    <ArrowRight className="h-4 w-4" strokeWidth={1.9} />
                  </>
                )}
              </button>
            )}

            {canDecide && !extracting && !isWithdrawal && (
              <>
                <button
                  type="button"
                  onClick={handleOpenReview}
                  className="inline-flex min-h-[42px] w-full items-center justify-center gap-2 rounded-[10px] bg-[#34594D] px-4 py-2 text-[14px] font-semibold text-white transition-colors duration-150 hover:bg-[#27453B] sm:w-auto"
                >
                  Review what to share
                  <ArrowRight className="h-4 w-4" strokeWidth={1.9} />
                </button>
                <button
                  type="button"
                  onClick={onRunExtraction}
                  className="inline-flex min-h-[42px] w-full items-center justify-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3.5 py-2 text-[13px] font-medium text-[#53625A] transition-colors hover:bg-[#F7F7F2] hover:text-[#28352F] sm:w-auto"
                >
                  <RefreshCw className="h-3.5 w-3.5" strokeWidth={1.8} />
                  Compare again
                </button>
              </>
            )}

            {canDecide && isWithdrawal && (
              <button
                type="button"
                onClick={handleOpenReview}
                className="inline-flex min-h-[42px] w-full items-center justify-center gap-2 rounded-[10px] bg-[#34594D] px-4 py-2 text-[14px] font-semibold text-white transition-colors duration-150 hover:bg-[#27453B] sm:w-auto"
              >
                Review removal
                <ArrowRight className="h-4 w-4" strokeWidth={1.9} />
              </button>
            )}

            {isPublished && (
              <>
                {canProposeWithdrawal ? (
                  <button
                    type="button"
                    onClick={onProposeCorrection}
                    disabled={proposingCorrection}
                    className="inline-flex min-h-[42px] w-full items-center justify-center gap-2 rounded-[10px] bg-[#34594D] px-4 py-2 text-[14px] font-semibold text-white transition-colors hover:bg-[#27453B] disabled:opacity-60 sm:w-auto"
                  >
                    {proposingCorrection ? (
                      <>
                        <Loader2 className="h-4 w-4 animate-spin" strokeWidth={2} />
                        Preparing the correction…
                      </>
                    ) : (
                      <>
                        Review correction
                        <ArrowRight className="h-4 w-4" strokeWidth={1.9} />
                      </>
                    )}
                  </button>
                ) : (
                  onSwitchToPharmacy &&
                  workspace.mode === "fixture" && (
                    <button
                      type="button"
                      onClick={onSwitchToPharmacy}
                      className="inline-flex min-h-[42px] w-full items-center justify-center gap-2 rounded-[10px] bg-[#34594D] px-4 py-2 text-[14px] font-semibold text-white transition-colors hover:bg-[#27453B] sm:w-auto"
                    >
                      {isWithdrawal
                        ? handoffRecord
                          ? "See Pharmacy’s check"
                          : "Check again as Pharmacy"
                        : "Open Pharmacy demo"}
                      <ArrowRight className="h-4 w-4" strokeWidth={1.9} />
                    </button>
                  )
                )}
                <button
                  type="button"
                  onClick={onOpenActivity}
                  className="inline-flex min-h-[42px] w-full items-center justify-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3.5 py-2 text-[13px] font-medium text-[#28352F] transition-colors hover:bg-[#F7F7F2] sm:w-auto"
                >
                  <History className="h-3.5 w-3.5 text-[#34594D]" strokeWidth={1.8} />
                  View activity
                </button>
              </>
            )}

            {(isRejected || isStale) && !extracting && (
              <>
                <button
                  type="button"
                  onClick={isWithdrawal ? onProposeCorrection : onRunExtraction}
                  disabled={proposingCorrection}
                  className="inline-flex min-h-[42px] w-full items-center justify-center gap-2 rounded-[10px] bg-[#34594D] px-4 py-2 text-[14px] font-semibold text-white transition-colors hover:bg-[#27453B] disabled:opacity-60 sm:w-auto"
                >
                  {isWithdrawal ? "Review correction again" : "Compare notes again"}
                </button>
                <button
                  type="button"
                  onClick={onOpenActivity}
                  className="inline-flex min-h-[42px] w-full items-center justify-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3.5 py-2 text-[13px] font-medium text-[#28352F] transition-colors hover:bg-[#F7F7F2] sm:w-auto"
                >
                  View activity
                </button>
              </>
            )}

            {(isWaiting || isUncertain || isFailed) && (
              <button
                type="button"
                onClick={onOpenActivity}
                className="inline-flex min-h-[42px] w-full items-center justify-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3.5 py-2 text-[13px] font-medium text-[#28352F] transition-colors hover:bg-[#F7F7F2] sm:w-auto"
              >
                <History className="h-3.5 w-3.5 text-[#34594D]" strokeWidth={1.8} />
                View activity
              </button>
            )}
          </div>
        </div>
      </section>

      {/* What Changed? Summary (Phase 2 Differentiator) */}
      {whatChanged?.has_correction && (
        <WhatChangedCard
          summary={whatChanged}
          onInspectDecision={onInspectDecision}
          onSwitchToBilling={workspace.mode === "fixture" ? onSwitchToBilling : undefined}
          onOpenTimeline={onOpenTimeline}
        />
      )}

      {/* Proposed Medicine Strip */}
      {proposedOrder && (
        <section
          aria-label="Proposed medicine"
          className="surface-card flex items-center justify-between gap-4 rounded-xl px-5 py-3.5"
        >
          <div className="flex items-center gap-3.5">
            <span
              className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-[#E8EFE8] text-[#34594D]"
              aria-hidden="true"
            >
              <Pill className="h-4 w-4" strokeWidth={1.85} />
            </span>
            <div>
              <span className="text-[12px] font-medium text-[#6E7D75]">Proposed medicine</span>
              <div className="flex flex-wrap items-baseline gap-x-2.5 gap-y-0.5">
                <p className="text-[15px] font-semibold text-[#28352F]">
                  {proposedOrder.drug_name}
                </p>
                <p className="text-[13px] text-[#53625A]">{proposedOrder.dose}</p>
              </div>
            </div>
          </div>
        </section>
      )}

      {/* Chronological Visit History & Compact Comparison Cards */}
      {earlierDoc && laterDoc && (
        <section aria-label="Visit note comparison" className="space-y-3">
          <div className="flex flex-wrap items-baseline justify-between gap-2">
            <h2 className="text-[16px] font-semibold tracking-[-0.01em] text-[#28352F]">
              Visit history
            </h2>
            <p className="text-[13px] text-[#6E7D75]">
              Select a visit to check the original wording.
            </p>
          </div>

          {/* Subtle Chronological Timeline Rail (Desktop/Tablet) */}
          <div
            aria-hidden="true"
            className="hidden items-center gap-3 px-1 text-[12px] font-medium text-[#6E7D75] md:grid md:grid-cols-2"
          >
            <div className="flex items-center gap-2">
              <span className="h-2.5 w-2.5 rounded-full border-2 border-[#668B76] bg-white" />
              <span className="tabular-nums font-semibold text-[#28352F]">
                {formatReadableDate(earlierDoc.observed_on)}
              </span>
              <span>Earlier note</span>
              <span className="ml-2 h-px flex-1 bg-[#DCE0D8]" />
            </div>
            <div className="flex items-center gap-2">
              <span
                className={`h-2.5 w-2.5 rounded-full border-2 ${
                  latestFact
                    ? "border-[#9A5B13] bg-[#FDF8EC]"
                    : "border-[#34594D] bg-[#34594D]"
                }`}
              />
              <span className="tabular-nums font-semibold text-[#28352F]">
                {formatReadableDate(laterDoc.observed_on)}
              </span>
              <span>{latestFact ? "Later note · Different account" : "Later note"}</span>
            </div>
          </div>

          {/* Compact Paired Cards */}
          <div className="grid gap-4 md:grid-cols-2">
            {[earlierDoc, laterDoc].map((doc, idx) => {
              const isLater = idx === 1;
              const excerpt = extractKeyVisitPassage(doc);
              const highlightDiscrepancy = isLater && Boolean(latestFact);
              return (
                <article
                  key={doc.document_id}
                  className={`flex flex-col justify-between gap-4 rounded-xl border p-5 transition-colors duration-200 ${
                    highlightDiscrepancy
                      ? "border-[#ECD49E] bg-[#FFFDF8] shadow-[0_1px_2px_rgba(154,91,19,0.06)]"
                      : "surface-card"
                  }`}
                >
                  <div className="space-y-3">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex items-baseline gap-2">
                        <span className="tabular-nums text-[15px] font-semibold text-[#28352F]">
                          {formatReadableDate(doc.observed_on)}
                        </span>
                        <span className="text-[13px] font-medium text-[#53625A]">
                          · {formatVisitKind(doc)}
                        </span>
                      </div>
                      <span
                        className={`rounded-md px-2 py-0.5 text-[11px] font-semibold ${
                          highlightDiscrepancy
                            ? "bg-[#F8EBCA] text-[#9A5B13]"
                            : "bg-[#F1F2EC] text-[#53625A]"
                        }`}
                      >
                        {isLater
                          ? highlightDiscrepancy
                            ? "Unconfirmed reaction"
                            : "Later visit"
                          : "Earlier visit"}
                      </span>
                    </div>

                    {excerpt ? (
                      <blockquote className="text-[15px] leading-relaxed text-[#28352F]">
                        “{excerpt}”
                      </blockquote>
                    ) : (
                      <p className="text-[14px] text-[#53625A]">
                        Open the note to read what the doctor wrote.
                      </p>
                    )}
                  </div>

                  {/* Clean Metadata + Action Footer */}
                  <div className="flex flex-wrap items-center justify-between gap-3 border-t border-[#EFEFE9] pt-3.5">
                    <button
                      type="button"
                      onClick={(e) => onOpenSource(doc, e.currentTarget)}
                      className="inline-flex min-h-[38px] items-center justify-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3.5 py-1.5 text-[13px] font-medium text-[#28352F] transition-colors hover:border-[#34594D] hover:bg-[#F7F7F2] hover:text-[#34594D]"
                    >
                      <FileText className="h-3.5 w-3.5" strokeWidth={1.75} />
                      Read original note
                    </button>

                    {doc.private_marker_present && (
                      <span className="inline-flex items-center gap-1.5 text-[12px] font-medium text-[#53625A]">
                        <Lock className="h-3.5 w-3.5 shrink-0 text-[#668B76]" strokeWidth={1.8} />
                        Private details hidden
                      </span>
                    )}
                  </div>
                </article>
              );
            })}
          </div>

          {/* Signed Addendum Card (when loaded) */}
          {addendumDoc && (
            <article className="animate-reveal flex flex-col justify-between gap-4 rounded-xl border border-[#CDDDCF] bg-[#F2F6F2]/70 p-5">
              <div className="space-y-2.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-baseline gap-2">
                    <span className="tabular-nums text-[15px] font-semibold text-[#28352F]">
                      {formatReadableDate(addendumDoc.observed_on)}
                    </span>
                    <span className="text-[13px] font-medium text-[#53625A]">
                      · {formatVisitKind(addendumDoc)}
                    </span>
                  </div>
                  <span className="rounded-md bg-[#E8EFE8] px-2 py-0.5 text-[11px] font-semibold text-[#34594D]">
                    Who had the reaction?
                  </span>
                </div>
                <blockquote className="text-[14px] leading-relaxed text-[#28352F]">
                  “{extractKeyVisitPassage(addendumDoc) ?? addendumDoc.title}”
                </blockquote>
              </div>
              <div className="flex flex-wrap items-center justify-between gap-3 border-t border-[#D4E2D5] pt-3.5">
                <button
                  type="button"
                  onClick={(e) => onOpenSource(addendumDoc, e.currentTarget)}
                  className="inline-flex min-h-[38px] items-center justify-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3.5 py-1.5 text-[13px] font-medium text-[#28352F] transition-colors hover:border-[#34594D] hover:bg-[#F7F7F2] hover:text-[#34594D]"
                >
                  <FileText className="h-3.5 w-3.5" strokeWidth={1.75} />
                  Read signed correction
                </button>
                <span className="inline-flex items-center gap-1.5 text-[12px] font-medium text-[#53625A]">
                  <Lock className="h-3.5 w-3.5 shrink-0 text-[#34594D]" strokeWidth={1.8} />
                  Only the clinical team can see family details and the signature
                </span>
              </div>
            </article>
          )}
        </section>
      )}

      {/* Signature Privacy Sharing Interaction */}
      {latestFact && reviewOpen && (
        <section
          ref={reviewSectionRef}
          aria-label="What Pharmacy will see"
          className="animate-reveal overflow-hidden rounded-xl border border-[#CBD0C6] bg-white shadow-[0_6px_20px_-8px_rgba(40,53,47,0.1)]"
        >
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[#E3E5DF] bg-[#F7F7F2] px-5 py-3.5 sm:px-6">
            <div className="flex items-center gap-2">
              <ShieldCheck className="h-4 w-4 shrink-0 text-[#34594D]" strokeWidth={1.9} />
              <h2 className="text-[16px] font-semibold tracking-[-0.01em] text-[#28352F]">
                {isPublished ? "What was shared with Pharmacy" : "What Pharmacy will see"}
              </h2>
            </div>
            <span className="text-[12px] font-medium text-[#53625A]">
              Only this summary can go to Pharmacy
            </span>
          </div>

          {/* Hard-Half Split: Shared vs Private */}
          <div className="grid lg:grid-cols-[1.25fr_1fr]">
            {/* Left Half: Exact Proposed Information */}
            <div className="p-5 sm:p-6">
              <div className="rounded-[10px] border border-[#E3E5DF] bg-[#F7F7F2] px-3.5 py-2.5 text-[13px] text-[#53625A]">
                <span className="font-semibold text-[#28352F]">Shared with: </span>
                {latestFact.review.audience}. Billing cannot see this summary.
              </div>

              <dl className="mt-4 grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div className="rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] p-3">
                  <dt className="text-[12px] font-medium text-[#6E7D75]">Medicine</dt>
                  <dd className="mt-0.5 text-[15px] font-semibold text-[#28352F]">{substanceCap}</dd>
                </div>
                <div className="rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] p-3">
                  <dt className="text-[12px] font-medium text-[#6E7D75]">
                    {isWithdrawal ? "Shared update" : "Reported reaction"}
                  </dt>
                  <dd className="mt-0.5 text-[15px] font-semibold text-[#28352F]">
                    {isWithdrawal
                      ? "Remove the earlier report because it was incorrect"
                      : latestFact.manifestation.charAt(0).toUpperCase() +
                        latestFact.manifestation.slice(1)}
                  </dd>
                </div>
                <div
                  className={`rounded-[10px] border p-3 ${
                    isWithdrawal
                      ? "border-[#F0C4C4] bg-[#FDF2F2]"
                      : "border-[#ECD49E] bg-[#FDF8EC]"
                  }`}
                >
                  <dt
                    className={`text-[12px] font-medium ${
                      isWithdrawal ? "text-[#A63232]" : "text-[#9A5B13]"
                    }`}
                  >
                    {isWithdrawal ? "Correction status" : "Is it confirmed?"}
                  </dt>
                  <dd
                    className={`mt-0.5 text-[14px] font-semibold ${
                      isWithdrawal ? "text-[#A63232]" : "text-[#9A5B13]"
                    }`}
                  >
                    {isWithdrawal
                      ? `Supersedes v${latestFact.supersedes_version ?? 1}`
                      : isUnconfirmed
                        ? "No. The reaction was reported only."
                        : latestFact.verification}
                  </dd>
                </div>
                <div className="rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] p-3">
                  <dt className="text-[12px] font-medium text-[#6E7D75]">Recorded date</dt>
                  <dd className="mt-0.5 tabular-nums text-[15px] font-semibold text-[#28352F]">
                    {formatReadableDate(latestFact.observed_on)}
                  </dd>
                </div>
              </dl>

              {/* Progressive Disclosure: Exact Canonical JSON & Integrity */}
              <details className="mt-4 rounded-[10px] border border-[#E3E5DF] bg-[#F7F7F2] p-3.5 text-[13px] text-[#53625A]">
                <summary className="flex cursor-pointer list-none items-center justify-between font-semibold text-[#34594D]">
                  <span>See exactly what is shared</span>
                  <ChevronDown className="h-4 w-4 shrink-0" strokeWidth={1.8} />
                </summary>
                <div className="mt-3 space-y-2.5 border-t border-[#E3E5DF] pt-3">
                  <pre
                    data-testid="canonical"
                    className="overflow-x-auto whitespace-pre-wrap break-all rounded-lg border border-[#E3E5DF] bg-white p-3 font-mono-data text-[12px] text-[#28352F]"
                  >
                    {latestFact.review.canonical}
                  </pre>
                  <dl className="grid grid-cols-[115px_1fr] gap-y-1.5 text-[12px]">
                    <dt className="text-[#6E7D75]">Receipt</dt>
                    <dd className="font-mono-data text-[#28352F]">{latestFact.receipt}</dd>
                    <dt className="text-[#6E7D75]">Version</dt>
                    <dd className="font-mono-data text-[#28352F]">
                      {latestFact.fact_id} (v{latestFact.version})
                    </dd>
                    <dt className="text-[#6E7D75]">Sent to</dt>
                    <dd className="font-mono-data text-[#28352F]">{latestFact.review.destination}</dd>
                    <dt className="text-[#6E7D75]">Sharing rule</dt>
                    <dd className="font-mono-data text-[#53625A]">{latestFact.review.policy}</dd>
                    <dt className="text-[#6E7D75]">Summary fingerprint (SHA-256)</dt>
                    <dd className="break-all font-mono-data text-[#53625A]">
                      {latestFact.approved_payload_sha256}
                    </dd>
                    <dt className="text-[#6E7D75]">Earlier source</dt>
                    <dd className="break-all font-mono-data text-[#53625A]">
                      v{latestFact.comparison_doc_version} ·{" "}
                      {latestFact.review.comparison_sha256.slice(0, 16)}…
                    </dd>
                    <dt className="text-[#6E7D75]">Later source</dt>
                    <dd className="break-all font-mono-data text-[#53625A]">
                      v{latestFact.source_doc_version} · {latestFact.source_doc_sha256.slice(0, 16)}…
                    </dd>
                  </dl>
                </div>
              </details>
            </div>

            {/* Right Half: What Stays Private */}
            <div className="flex flex-col justify-between border-t border-[#E3E5DF] bg-[#F2F6F2] p-5 sm:p-6 lg:border-l lg:border-t-0">
              <div className="space-y-3.5">
                <div className="flex items-center gap-2 text-[15px] font-semibold text-[#28352F]">
                  <Lock className="h-4 w-4 shrink-0 text-[#34594D]" strokeWidth={1.9} />
                  {isWithdrawal
                    ? "Family details and signature stay private."
                    : "The full visit notes stay private."}
                </div>
                <p className="text-[14px] leading-relaxed text-[#46564E]">
                  {isWithdrawal
                    ? "Pharmacy sees that the earlier report was withdrawn. Only the clinical team sees who had the reaction and who signed the correction."
                    : "Pharmacy gets the summary only. Full notes and personal details stay in the patient chart."}
                </p>
                <div className="rounded-[10px] border border-[#D4E2D5] bg-white/85 p-3.5 text-[13px] leading-relaxed text-[#53625A]">
                  {isWithdrawal
                    ? "Approving removes the report from use right away. Any alert or handoff based on it becomes out of date. The medicine still needs review."
                    : "Approving lets Pharmacy see this summary. The reaction still needs review, and the medicine has not been cleared."}
                </div>
              </div>

              {(outbox || isPublished) && (
                <div
                  aria-live="polite"
                  className="mt-5 rounded-[10px] border border-[#D4E2D5] bg-white p-3.5 text-[13px]"
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-semibold text-[#28352F]">Delivery status</span>
                    <span
                      className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${
                        isPublished
                          ? "bg-[#EDF7F1] text-[#1F6E4A]"
                          : isFailed
                            ? "bg-[#FDF2F2] text-[#A63232]"
                            : "bg-[#E8EFE8] text-[#34594D]"
                      }`}
                    >
                      {isPublished
                        ? "Verified"
                        : isFailed
                          ? "Stopped"
                          : isUncertain
                            ? "Checking delivery"
                            : "Waiting"}
                    </span>
                  </div>
                  {progressEvents.length > 0 && (
                    <p className="mt-1.5 text-[12px] text-[#6E7D75]">
                      Latest update:{" "}
                      {progressEvents[progressEvents.length - 1].stage.replaceAll("_", " ")}
                    </p>
                  )}
                  {outbox && (
                    <details className="mt-2 text-[12px] text-[#6E7D75]">
                      <summary className="cursor-pointer font-medium text-[#34594D]">
                        Delivery details
                      </summary>
                      <dl className="mt-2 space-y-1 font-mono-data text-[11px] text-[#53625A]">
                        <div>Delivery ID: {outbox.publication_id}</div>
                        <div>Status: {outbox.state}</div>
                        {outbox.remote_memory_id && (
                          <div>Shared record: {outbox.remote_memory_id}</div>
                        )}
                        {outbox.meko_conversation_id && (
                          <div>Session ref: {outbox.meko_conversation_id}</div>
                        )}
                      </dl>
                    </details>
                  )}
                </div>
              )}
            </div>
          </div>

          {/* Review Action Bar */}
          {canDecide && (
            <div className="flex flex-col-reverse gap-2.5 border-t border-[#E3E5DF] bg-[#F7F7F2] px-5 py-3.5 sm:flex-row sm:items-center sm:justify-end sm:px-6">
              <button
                type="button"
                onClick={onReject}
                disabled={submittingDecision}
                className="inline-flex min-h-[42px] items-center justify-center gap-2 rounded-[10px] border border-[#CBD0C6] bg-white px-4 py-2 text-[14px] font-medium text-[#28352F] transition-colors hover:border-[#F0C4C4] hover:bg-[#FDF2F2] hover:text-[#A63232] disabled:opacity-60"
              >
                <XCircle className="h-4 w-4" strokeWidth={1.8} />
                {isWithdrawal ? "Keep earlier report" : "Don’t share"}
              </button>
              <button
                type="button"
                onClick={onApprove}
                disabled={submittingDecision}
                className="inline-flex min-h-[42px] items-center justify-center gap-2 rounded-[10px] bg-[#34594D] px-5 py-2 text-[14px] font-semibold text-white transition-colors hover:bg-[#27453B] disabled:opacity-60"
              >
                {submittingDecision ? (
                  <>
                    <Loader2 className="h-4 w-4 animate-spin" strokeWidth={2} />
                    Recording approval…
                  </>
                ) : (
                  <>
                    <Send className="h-4 w-4" strokeWidth={1.85} />
                    {isWithdrawal ? "Approve removal" : "Approve and share"}
                  </>
                )}
              </button>
            </div>
          )}
        </section>
      )}

      {/* Clinical Handoff Card (after verified publication) */}
      {isPublished && (
        <section
          aria-label="Clinical handoff"
          className="surface-card space-y-4 rounded-xl p-5"
        >
          <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
            <div className="max-w-[58ch]">
              <h2 className="text-[15px] font-semibold text-[#28352F]">
                {isWithdrawal ? "Updated note for the next care team" : "Note for the next care team"}
              </h2>
              <p className="mt-1 text-[14px] leading-relaxed text-[#53625A]">
                {pharmacyAlert
                  ? isWithdrawal
                    ? "Pharmacy checked again after the correction. Save a new handoff note that explains what changed and what is still unknown."
                    : "Pharmacy flagged this medicine for review. Save a handoff note so the next care team can see why."
                  : isWithdrawal
                    ? "Ask Pharmacy to check again after the correction. Then save an updated handoff note."
                    : `Ask Pharmacy to check the medicine. Then save a note for the next team in ${workspace.patient_name}’s chart.`}
              </p>
              {handoffRecord && (
                <div className="mt-3 space-y-2">
                  <p className="inline-flex flex-wrap items-center gap-x-1.5 gap-y-0.5 rounded-lg bg-[#EDF7F1] px-3 py-1 text-[13px] font-medium text-[#1F6E4A] ring-1 ring-[#B9DFC8]">
                    <CheckCircle2 className="h-4 w-4 shrink-0" strokeWidth={1.85} />
                    <span>
                      {isWithdrawal
                        ? "Revised handoff saved and verified"
                        : "Handoff saved and verified"}
                    </span>
                    {handoffRecord.artifact_sha256 && (
                      <span className="whitespace-nowrap font-mono-data text-[11px] text-[#1F6E4A]/80">
                        · {handoffRecord.artifact_sha256.slice(0, 12)}…
                      </span>
                    )}
                  </p>
                  {handoffNoteText && (
                    <p className="rounded-[10px] border border-[#E3E5DF] bg-[#FAFAF7] p-3 text-[13px] leading-relaxed text-[#46564E]">
                      {handoffNoteText}
                    </p>
                  )}
                </div>
              )}
            </div>

            <button
              type="button"
              onClick={onCreateHandoff}
              disabled={creatingHandoff || !pharmacyAlert}
              className="inline-flex min-h-[42px] shrink-0 items-center justify-center gap-2 rounded-[10px] border border-[#34594D] bg-white px-4 py-2 text-[14px] font-semibold text-[#34594D] transition-colors hover:bg-[#E8EFE8] disabled:cursor-not-allowed disabled:opacity-50"
            >
              <FileCheck2 className="h-4 w-4" strokeWidth={1.8} />
              {creatingHandoff
                ? "Saving handoff…"
                : isWithdrawal
                  ? "Prepare updated handoff"
                  : "Save handoff note"}
            </button>
          </div>
        </section>
      )}

      {/* Discoverable Correction Trigger (after v1 is shared) */}
      {canLoadAddendum && (
        <section
          aria-label="Record correction addendum"
          className="rounded-xl border border-[#CDDDCF] bg-[#F2F6F2] p-5"
        >
          <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
            <div className="max-w-[58ch]">
              <h2 className="text-[15px] font-semibold text-[#28352F]">
                Try a correction in this demo
              </h2>
              <p className="mt-1 text-[14px] leading-relaxed text-[#46564E]">
                Load a signed note showing that the reaction to penicillin happened to a family member instead of {workspace.patient_name}.
              </p>
            </div>
            <button
              type="button"
              onClick={onLoadAddendum}
              disabled={loadingAddendum}
              className="inline-flex min-h-[42px] shrink-0 items-center justify-center gap-2 rounded-[10px] bg-[#34594D] px-4 py-2 text-[14px] font-semibold text-white transition-colors hover:bg-[#27453B] disabled:opacity-60"
            >
              {loadingAddendum ? (
                <>
                  <Loader2 className="h-4 w-4 animate-spin" strokeWidth={2} />
                  Loading correction…
                </>
              ) : (
                <>
                  <FileText className="h-4 w-4" strokeWidth={1.85} />
                  Load signed correction
                </>
              )}
            </button>
          </div>
        </section>
      )}
    </div>
  );
}
