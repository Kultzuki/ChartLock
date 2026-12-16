"use client";

import { useEffect, useRef } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  FileCheck2,
  History,
  Loader2,
  ShieldCheck,
  X,
} from "lucide-react";
import type { HistoricalReplayView } from "@/lib/types";
import { formatReadableDate, formatReadableTime } from "@/lib/format";

interface HistoricalReplayDrawerProps {
  open: boolean;
  loading: boolean;
  error: string | null;
  replay: HistoricalReplayView | null;
  onClose: () => void;
}

function formatOutcomeTitle(outcome: string): string {
  switch (outcome) {
    case "review_required":
      return "Review required";
    case "handoff_prepared":
      return "Clinical handoff prepared";
    case "history_unresolved":
      return "History unresolved";
    case "pending_payer_review":
      return "Pending payer review";
    default:
      return outcome.replaceAll("_", " ");
  }
}

export function HistoricalReplayDrawer({
  open,
  loading,
  error,
  replay,
  onClose,
}: HistoricalReplayDrawerProps) {
  const closeBtnRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    closeBtnRef.current?.focus();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const snapshotExplanation =
    (typeof replay?.evidence_snapshot?.explanation === "string"
      ? replay.evidence_snapshot.explanation
      : null) ??
    (typeof replay?.evidence_snapshot?.note === "string" ? replay.evidence_snapshot.note : null);

  return (
    <div
      className="fixed inset-0 z-50 flex justify-end"
      role="dialog"
      aria-modal="true"
      aria-labelledby="historical-replay-title"
    >
      <div
        className="animate-backdrop fixed inset-0 bg-[#1B2620]/35 backdrop-blur-[1px]"
        onClick={onClose}
        aria-hidden="true"
      />

      <aside className="animate-drawer relative z-10 flex h-full w-full max-w-[600px] flex-col border-l border-[#E3E5DF] bg-white shadow-2xl">
        {/* Header */}
        <div className="flex items-start justify-between gap-4 border-b border-[#E3E5DF] bg-[#F7F7F2] px-5 py-4 sm:px-6">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <span
                className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${
                  replay?.is_historical
                    ? "bg-[#F1F2EC] text-[#53625A] ring-1 ring-[#CBD0C6]"
                    : "bg-[#EDF7F1] text-[#1F6E4A] ring-1 ring-[#B9DFC8]"
                }`}
              >
                <History className="h-3 w-3" strokeWidth={1.9} />
                {replay?.is_historical ? "Historical — Not current" : "Recorded decision"}
              </span>
              {replay && (
                <span className="inline-flex items-center gap-1 rounded-full bg-[#E8EFE8] px-2.5 py-0.5 text-[11px] font-medium text-[#34594D]">
                  <ShieldCheck className="h-3 w-3" strokeWidth={1.9} />
                  No live AI rerun
                </span>
              )}
            </div>
            <h2
              id="historical-replay-title"
              className="mt-1.5 text-[18px] font-semibold tracking-[-0.015em] text-[#28352F]"
            >
              {replay ? formatOutcomeTitle(replay.outcome) : "Historical decision replay"}
            </h2>
            {replay && (
              <p className="mt-0.5 text-[13px] text-[#53625A]">
                Recorded on {formatReadableDate(replay.created_at)} at{" "}
                {formatReadableTime(replay.created_at)} · {replay.role} role
              </p>
            )}
          </div>

          <button
            ref={closeBtnRef}
            type="button"
            onClick={onClose}
            aria-label="Close historical replay"
            className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] border border-[#CBD0C6] bg-white text-[#53625A] transition-colors hover:bg-[#F7F7F2] hover:text-[#28352F]"
          >
            <X className="h-4 w-4" strokeWidth={2} />
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 space-y-5 overflow-y-auto px-5 py-5 sm:px-6">
          {loading ? (
            <div className="flex items-center gap-2.5 rounded-xl border border-[#E3E5DF] bg-[#FAFAF7] p-5 text-[14px] text-[#53625A]">
              <Loader2 className="h-4 w-4 animate-spin text-[#34594D]" strokeWidth={2} />
              Verifying recorded hashes and loading historical snapshot…
            </div>
          ) : error ? (
            <div
              role="alert"
              className="flex items-start gap-2.5 rounded-xl border border-[#F0C4C4] bg-[#FDF2F2] p-4 text-[14px] text-[#A63232]"
            >
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" strokeWidth={1.9} />
              <div>
                <p className="font-semibold">Unable to verify historical decision</p>
                <p className="mt-0.5 text-[13px]">{error}</p>
              </div>
            </div>
          ) : replay ? (
            <>
              {/* Why it became outdated + Replacement */}
              {replay.is_historical && (
                <div className="rounded-xl border border-[#F0C4C4] bg-[#FDF2F2] p-4 text-[13px]">
                  <div className="flex items-center gap-2 font-semibold text-[#A63232]">
                    <AlertTriangle className="h-4 w-4 shrink-0" strokeWidth={1.9} />
                    Why this decision is now outdated
                  </div>
                  <p className="mt-1 leading-relaxed text-[#7A2727]">
                    {replay.outdated_reason ??
                      "An underlying shared fact was withdrawn after a signed clinical correction."}
                  </p>
                  {replay.outdated_at && (
                    <p className="mt-1.5 text-[12px] text-[#8E3A3A]">
                      Marked outdated on {formatReadableDate(replay.outdated_at)} at{" "}
                      {formatReadableTime(replay.outdated_at)}
                    </p>
                  )}
                  <div className="mt-2.5 border-t border-[#F0C4C4]/80 pt-2 text-[12px] text-[#7A2727]">
                    <span className="font-semibold">Replaced by: </span>
                    {replay.superseded_by_decision_id ? (
                      <span className="font-mono-data">{replay.superseded_by_decision_id}</span>
                    ) : (
                      <span>Awaiting revised decision after verification</span>
                    )}
                  </div>
                </div>
              )}

              {/* What was known at the time */}
              {snapshotExplanation && (
                <div className="rounded-xl border border-[#E3E5DF] bg-[#FAFAF7] p-4">
                  <h3 className="text-[13px] font-semibold text-[#28352F]">
                    What was known at the time
                  </h3>
                  <p className="mt-1.5 text-[14px] leading-relaxed text-[#46564E]">
                    {snapshotExplanation}
                  </p>
                </div>
              )}

              {/* Key Provenance Summary */}
              <dl className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div className="rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] p-3">
                  <dt className="text-[12px] font-medium text-[#6E7D75]">Rule applied</dt>
                  <dd className="mt-0.5 font-mono-data text-[13px] font-semibold text-[#28352F]">
                    {replay.rule_id} v{replay.rule_version}
                  </dd>
                </div>
                <div className="rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] p-3">
                  <dt className="text-[12px] font-medium text-[#6E7D75]">Shared fact used</dt>
                  <dd className="mt-0.5 font-mono-data text-[13px] font-semibold text-[#28352F]">
                    {replay.fact_id ? `${replay.fact_id} (v${replay.fact_version})` : "None"}
                  </dd>
                </div>
                <div className="rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] p-3">
                  <dt className="text-[12px] font-medium text-[#6E7D75]">Disclosure approved by</dt>
                  <dd className="mt-0.5 text-[13px] font-semibold text-[#28352F]">
                    {replay.approved_by ?? "Not applicable"}
                  </dd>
                  {replay.approved_at && (
                    <dd className="mt-0.5 text-[11px] text-[#6E7D75]">
                      {formatReadableDate(replay.approved_at)} at{" "}
                      {formatReadableTime(replay.approved_at)}
                    </dd>
                  )}
                </div>
                <div className="rounded-[10px] border border-[#B9DFC8] bg-[#EDF7F1] p-3">
                  <dt className="text-[12px] font-medium text-[#1F6E4A]">Record verification</dt>
                  <dd className="mt-0.5 inline-flex items-center gap-1.5 text-[13px] font-semibold text-[#1F6E4A]">
                    <CheckCircle2 className="h-3.5 w-3.5" strokeWidth={1.9} />
                    Stored hashes verified
                  </dd>
                  <dd className="mt-0.5 text-[11px] text-[#1F6E4A]/80">
                    0 model calls · 0 fresh lookups
                  </dd>
                </div>
              </dl>

              {/* Clinical Source Documents Used (Clinical Role Only) */}
              {replay.source_documents.length > 0 && (
                <div className="space-y-2">
                  <h3 className="text-[13px] font-semibold text-[#28352F]">
                    Medical record versions used
                  </h3>
                  <ul className="space-y-2">
                    {replay.source_documents.map((doc) => (
                      <li
                        key={`${doc.document_id}-v${doc.version}`}
                        className="flex items-start justify-between gap-3 rounded-[10px] border border-[#E3E5DF] bg-white p-3 text-[13px]"
                      >
                        <div className="min-w-0">
                          <div className="font-semibold text-[#28352F]">{doc.title}</div>
                          <div className="mt-0.5 text-[12px] text-[#6E7D75]">
                            {formatReadableDate(doc.observed_on)} ·{" "}
                            <span className="font-mono-data">
                              {doc.document_id} v{doc.version}
                            </span>
                          </div>
                        </div>
                        <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-[#EDF7F1] px-2 py-0.5 text-[11px] font-semibold text-[#1F6E4A]">
                          <FileCheck2 className="h-3 w-3" strokeWidth={1.9} />
                          SHA-256 ok
                        </span>
                      </li>
                    ))}
                  </ul>
                </div>
              )}

              {/* Progressive Disclosure: Technical Evidence & Hashes */}
              <details className="rounded-[10px] border border-[#E3E5DF] bg-[#F7F7F2] p-3.5 text-[12px] text-[#53625A]">
                <summary className="flex cursor-pointer list-none items-center justify-between font-semibold text-[#34594D]">
                  <span>Technical evidence, dependencies &amp; hashes</span>
                  <ChevronDown className="h-4 w-4 shrink-0" strokeWidth={1.8} />
                </summary>
                <dl className="mt-3 space-y-1.5 border-t border-[#E3E5DF] pt-3 font-mono-data text-[11px]">
                  <div>Decision ID: {replay.decision_id}</div>
                  {replay.publication_id && <div>Publication ID: {replay.publication_id}</div>}
                  {replay.fact_digest && (
                    <div className="break-all">Fact SHA-256: {replay.fact_digest}</div>
                  )}
                  {replay.artifact_sha256 && (
                    <div className="break-all">Artifact SHA-256: {replay.artifact_sha256}</div>
                  )}
                  {replay.approval_policy_version && (
                    <div>Policy: {replay.approval_policy_version}</div>
                  )}
                  {replay.dependencies.length > 0 && (
                    <div className="pt-1">
                      Dependencies:{" "}
                      {replay.dependencies
                        .map((d) =>
                          d.depends_on_decision_id
                            ? `indirect -> ${d.depends_on_decision_id}`
                            : `direct -> ${d.depends_on_fact_id} v${d.depends_on_fact_version}`
                        )
                        .join(", ")}
                    </div>
                  )}
                </dl>
              </details>
            </>
          ) : null}
        </div>
      </aside>
    </div>
  );
}
