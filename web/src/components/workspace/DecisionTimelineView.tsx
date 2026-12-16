"use client";

import { useEffect, useState } from "react";
import {
  CheckCircle2,
  ChevronDown,
  Clock,
  CloudOff,
  Database,
  Download,
  FileCheck2,
  FileText,
  GitBranch,
  History,
  Info,
  Loader2,
  ShieldAlert,
  ShieldCheck,
} from "lucide-react";
import type {
  AuthenticatedPrincipal,
  DecisionTimelineView as DecisionTimelineData,
  EvidenceChecksView,
  TimelineEntry,
  VerifiedArtifactDownload,
} from "@/lib/types";
import { formatReadableDate, formatReadableTime, formatRoleLabel } from "@/lib/format";
import { EvidenceQualityPanel } from "./EvidenceQualityPanel";

interface DecisionTimelineViewProps {
  principal: AuthenticatedPrincipal | null;
  timeline: DecisionTimelineData | null;
  evidenceChecks?: EvidenceChecksView | null;
  loading: boolean;
  error: string | null;
  onInspectDecision: (decisionId: string, triggerEl: HTMLButtonElement | null) => void;
  onOpenSourceById?: (docId: string, triggerEl: HTMLButtonElement | null) => void;
  onDownloadArtifact?: (decisionId: string) => Promise<VerifiedArtifactDownload | null>;
  onSwitchRole?: (username: string) => void;
}

function getInitials(name: string): string {
  return name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((p) => p[0]?.toUpperCase() ?? "")
    .join("");
}

function sourceLayerBadge(entry: TimelineEntry) {
  switch (entry.source_layer) {
    case "gateway_denial_before_retrieval":
      return {
        label: "Gateway · Blocked before retrieval",
        classes: "bg-[#FDF2F2] text-[#A63232] ring-1 ring-[#F0C4C4]",
        icon: ShieldAlert,
      };
    case "clinical_artifact":
      return {
        label: "Verified clinical artifact",
        classes: "bg-[#EDF7F1] text-[#1F6E4A] ring-1 ring-[#B9DFC8]",
        icon: FileCheck2,
      };
    case "meko_cloud":
      return {
        label: "Meko Cloud · Verified trace",
        classes: "bg-[#EDF7F1] text-[#1F6E4A] ring-1 ring-[#B9DFC8]",
        icon: ShieldCheck,
      };
    case "meko_fixture":
      return {
        label: "Meko memory · Local fixture (no cloud trace)",
        classes: "bg-[#FDF8EC] text-[#9A5B13] ring-1 ring-[#ECD49E]",
        icon: CloudOff,
      };
    default:
      return {
        label: "PostgreSQL · Verified record",
        classes: "bg-[#F1F2EC] text-[#53625A] ring-1 ring-[#E3E5DF]",
        icon: Database,
      };
  }
}

function outcomeToneClasses(tone: string): string {
  switch (tone) {
    case "emerald":
      return "bg-[#EDF7F1] text-[#1F6E4A] ring-1 ring-[#B9DFC8]";
    case "amber":
      return "bg-[#FDF8EC] text-[#9A5B13] ring-1 ring-[#ECD49E]";
    case "crimson":
      return "bg-[#FDF2F2] text-[#A63232] ring-1 ring-[#F0C4C4]";
    default:
      return "bg-[#F1F2EC] text-[#53625A] ring-1 ring-[#E3E5DF]";
  }
}

export function DecisionTimelineView({
  principal,
  timeline,
  evidenceChecks,
  loading,
  error,
  onInspectDecision,
  onOpenSourceById,
  onDownloadArtifact,
  onSwitchRole,
}: DecisionTimelineViewProps) {
  const [selectedStage, setSelectedStage] = useState<string>("after_correction");
  const [downloadingId, setDownloadingId] = useState<string | null>(null);
  const [downloadedArtifact, setDownloadedArtifact] = useState<VerifiedArtifactDownload | null>(
    null
  );
  const [artifactError, setArtifactError] = useState<string | null>(null);

  // Pick the most recent recorded snapshot whenever timeline data changes
  useEffect(() => {
    if (!timeline?.snapshots.length) return;
    const latestRecorded = [...timeline.snapshots].reverse().find((s) => s.recorded);
    setSelectedStage(latestRecorded?.stage_key ?? timeline.snapshots[0].stage_key);
    setDownloadedArtifact(null);
    setArtifactError(null);
  }, [timeline]);

  if (principal?.role === "demo_coordinator") {
    return (
      <div className="mx-auto max-w-[920px] space-y-5 px-4 py-6 sm:px-6 sm:py-7 lg:px-8">
        <section className="surface-card rounded-xl p-6">
          <h1 className="text-[20px] font-bold text-[#28352F]">
            Decision timelines are strictly role-scoped
          </h1>
          <p className="mt-2 max-w-[60ch] text-[14px] leading-relaxed text-[#53625A]">
            To inspect chronological evidence, rules, approvals, and historical replay, select one
            of the authenticated clinical, pharmacy, or billing roles so ChartLock enforces that
            role’s exact evidence permissions.
          </p>
          {onSwitchRole && (
            <div className="mt-4 flex flex-wrap gap-2">
              <button
                type="button"
                onClick={() => onSwitchRole("clinician_1")}
                className="inline-flex min-h-[40px] items-center rounded-[10px] bg-[#34594D] px-4 py-2 text-[13px] font-semibold text-white hover:bg-[#27453B]"
              >
                Open as Clinical
              </button>
              <button
                type="button"
                onClick={() => onSwitchRole("pharmacist_1")}
                className="inline-flex min-h-[40px] items-center rounded-[10px] border border-[#CBD0C6] bg-white px-4 py-2 text-[13px] font-semibold text-[#28352F] hover:border-[#34594D]"
              >
                Open as Pharmacy
              </button>
              <button
                type="button"
                onClick={() => onSwitchRole("billing_1")}
                className="inline-flex min-h-[40px] items-center rounded-[10px] border border-[#CBD0C6] bg-white px-4 py-2 text-[13px] font-semibold text-[#28352F] hover:border-[#34594D]"
              >
                Open as Billing
              </button>
            </div>
          )}
        </section>
      </div>
    );
  }

  const handleDownload = async (decisionId: string) => {
    if (!onDownloadArtifact) return;
    setDownloadingId(decisionId);
    setArtifactError(null);
    try {
      const res = await onDownloadArtifact(decisionId);
      setDownloadedArtifact(res);
    } catch (err) {
      setArtifactError(
        err instanceof Error ? err.message : "Unable to verify clinical artifact download."
      );
    } finally {
      setDownloadingId(null);
    }
  };

  if (loading && !timeline) {
    return (
      <div
        className="mx-auto max-w-[1000px] space-y-5 px-4 py-7 sm:px-6 lg:px-8"
        aria-busy="true"
      >
        <div className="h-16 animate-pulse rounded-xl bg-[#E3E5DF]" />
        <div className="h-44 animate-pulse rounded-xl border border-[#E3E5DF] bg-white" />
        <div className="h-64 animate-pulse rounded-xl border border-[#E3E5DF] bg-white" />
      </div>
    );
  }

  if (error) {
    return (
      <div className="mx-auto max-w-[1000px] px-4 py-7 sm:px-6 lg:px-8">
        <div
          role="alert"
          className="rounded-xl border border-[#F0C4C4] bg-[#FDF2F2] p-4 text-[14px] text-[#A63232]"
        >
          {error}
        </div>
      </div>
    );
  }

  if (!timeline) return null;

  const activeSnapshot =
    timeline.snapshots.find((s) => s.stage_key === selectedStage) ?? timeline.snapshots[0] ?? null;

  return (
    <div className="mx-auto max-w-[1000px] space-y-6 px-4 py-6 sm:px-6 sm:py-7 lg:px-8">
      {/* Patient & Role Identity Header */}
      <section
        aria-label="Decision timeline overview"
        className="flex flex-col gap-4 border-b border-[#E3E5DF] pb-5 sm:flex-row sm:items-center sm:justify-between"
      >
        <div className="flex items-center gap-3.5">
          <div
            aria-hidden="true"
            className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-xl border border-[#CDDDCF] bg-[#E8EFE8] text-[14px] font-semibold text-[#34594D]"
          >
            {getInitials(timeline.patient.full_name)}
          </div>
          <div className="min-w-0">
            <h1 className="text-[24px] font-bold leading-tight tracking-[-0.025em] text-[#28352F] sm:text-[26px]">
              Decision timeline · {timeline.patient.full_name}
            </h1>
            <p className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[13px] text-[#53625A]">
              <span>
                Patient{" "}
                <span className="tabular-nums font-medium text-[#28352F]">
                  {timeline.patient.patient_id}
                </span>
              </span>
              <span aria-hidden="true" className="text-[#CBD0C6]">
                ·
              </span>
              <span>{formatRoleLabel(timeline.viewer_role)} view</span>
              <span aria-hidden="true" className="text-[#CBD0C6]">
                ·
              </span>
              <span>Born {formatReadableDate(timeline.patient.dob)}</span>
              <span aria-hidden="true" className="text-[#CBD0C6]">
                ·
              </span>
              <span className="text-[#6E7D75]">Demo · Fictional patient</span>
            </p>
          </div>
        </div>

        <span className="inline-flex shrink-0 items-center gap-1.5 self-start rounded-full bg-[#E8EFE8] px-3 py-1 text-[12px] font-semibold text-[#34594D] ring-1 ring-[#CDDDCF] sm:self-center">
          <History className="h-3.5 w-3.5" strokeWidth={1.85} />
          Recorded history · No live AI rerun
        </span>
      </section>

      {/* Honest Provider Trace Provenance Notice */}
      <div className="flex items-start gap-2.5 rounded-xl border border-[#E3E5DF] bg-[#F1F2EC]/80 px-4 py-3 text-[13px] leading-relaxed text-[#53625A]">
        <Info className="mt-0.5 h-4 w-4 shrink-0 text-[#34594D]" strokeWidth={1.85} />
        <p>{timeline.provider_trace_status}</p>
      </div>

      {/* Stage Snapshots: Before sharing | After sharing | After correction */}
      <section aria-label="Decision snapshots" className="surface-card overflow-hidden rounded-xl">
        <div className="flex flex-col gap-3 border-b border-[#E3E5DF] bg-[#F7F7F2] px-5 py-4 sm:flex-row sm:items-center sm:justify-between">
          <div className="flex items-center gap-2.5">
            <span
              aria-hidden="true"
              className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-[#E8EFE8] text-[#34594D]"
            >
              <GitBranch className="h-4 w-4" strokeWidth={1.9} />
            </span>
            <div>
              <h2 className="text-[16px] font-semibold text-[#28352F]">
                Compare decision snapshots
              </h2>
              <p className="text-[12px] text-[#6E7D75]">
                Inspect recorded state before sharing, after sharing, and after correction without
                re-running AI.
              </p>
            </div>
          </div>

          {timeline.snapshots.length > 1 && (
            <div
              role="tablist"
              aria-label="Timeline snapshots"
              className="grid shrink-0 grid-cols-3 rounded-[10px] border border-[#E3E5DF] bg-[#EFEFE9] p-0.5 sm:inline-flex"
            >
              {timeline.snapshots.map((snap) => {
                const active = snap.stage_key === activeSnapshot?.stage_key;
                return (
                  <button
                    key={snap.stage_key}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    onClick={() => setSelectedStage(snap.stage_key)}
                    className={`min-h-[36px] whitespace-nowrap rounded-[8px] px-1.5 py-1 text-[11px] font-semibold transition-colors sm:px-3 sm:text-[12px] ${
                      active
                        ? "bg-white text-[#28352F] shadow-[0_1px_2px_rgba(40,53,47,0.08)] ring-1 ring-[#DCE0D8]"
                        : "text-[#53625A] hover:text-[#28352F]"
                    }`}
                  >
                    {snap.label}
                  </button>
                );
              })}
            </div>
          )}
        </div>

        {activeSnapshot && (
          <div role="tabpanel" className="animate-reveal space-y-4 p-5">
            <div className="flex flex-wrap items-center gap-2">
              <span
                className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${
                  activeSnapshot.recorded
                    ? activeSnapshot.is_historical
                      ? "bg-[#F1F2EC] text-[#53625A] ring-1 ring-[#CBD0C6]"
                      : "bg-[#EDF7F1] text-[#1F6E4A] ring-1 ring-[#B9DFC8]"
                    : "bg-[#FDF8EC] text-[#9A5B13] ring-1 ring-[#ECD49E]"
                }`}
              >
                {activeSnapshot.recorded
                  ? activeSnapshot.is_historical
                    ? "Historical snapshot"
                    : "Recorded current stage"
                  : "Illustrative stage · Not recorded yet"}
              </span>
              {activeSnapshot.fact_version !== null && (
                <span className="rounded-full bg-[#E8EFE8] px-2.5 py-0.5 font-mono-data text-[11px] font-semibold text-[#34594D]">
                  Shared fact v{activeSnapshot.fact_version}
                </span>
              )}
            </div>

            <div className="space-y-1">
              <h3 className="text-[16px] font-semibold text-[#28352F]">
                {activeSnapshot.headline}
              </h3>
              <p className="max-w-[68ch] text-[14px] leading-relaxed text-[#53625A]">
                {activeSnapshot.why_changed}
              </p>
            </div>

            <dl className="grid gap-3 sm:grid-cols-2">
              {activeSnapshot.pharmacy_status && (
                <div className="rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] p-3.5">
                  <dt className="text-[12px] font-medium text-[#6E7D75]">Pharmacy decision</dt>
                  <dd className="mt-1 text-[14px] font-semibold text-[#28352F]">
                    {activeSnapshot.pharmacy_status}
                  </dd>
                </div>
              )}
              {activeSnapshot.clinical_status && (
                <div className="rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] p-3.5">
                  <dt className="text-[12px] font-medium text-[#6E7D75]">Clinical record</dt>
                  <dd className="mt-1 text-[14px] font-semibold text-[#28352F]">
                    {activeSnapshot.clinical_status}
                  </dd>
                </div>
              )}
              {activeSnapshot.billing_status && (
                <div className="rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] p-3.5 sm:col-span-2">
                  <dt className="text-[12px] font-medium text-[#6E7D75]">Billing claim record</dt>
                  <dd className="mt-1 text-[14px] font-semibold text-[#28352F]">
                    {activeSnapshot.billing_status}
                  </dd>
                </div>
              )}
            </dl>

            {activeSnapshot.decision_ids.length > 0 && (
              <div className="flex flex-wrap items-center gap-2 pt-1">
                {activeSnapshot.decision_ids.map((id, idx) => (
                  <button
                    key={id}
                    type="button"
                    onClick={(e) => onInspectDecision(id, e.currentTarget)}
                    className="inline-flex min-h-[36px] items-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3.5 py-1.5 text-[12px] font-semibold text-[#28352F] transition-colors hover:border-[#34594D] hover:text-[#34594D]"
                  >
                    <History className="h-3.5 w-3.5 text-[#34594D]" strokeWidth={1.85} />
                    {activeSnapshot.decision_ids.length > 1
                      ? idx === 0
                        ? activeSnapshot.is_historical
                          ? "Inspect Pharmacy decision (Historical)"
                          : "Inspect Pharmacy decision (Current)"
                        : activeSnapshot.is_historical
                          ? "Inspect Clinical handoff (Historical)"
                          : "Inspect Clinical handoff (Current)"
                      : activeSnapshot.is_historical
                        ? "Inspect recorded decision (Historical)"
                        : "Inspect recorded decision"}
                  </button>
                ))}
              </div>
            )}
          </div>
        )}
      </section>

      {/* Unaffected Control Card (Shown ONLY when authorized for viewer) */}
      {timeline.unaffected_control && (
        <section
          aria-label="Unaffected control"
          className="rounded-xl border border-[#B9DFC8] bg-[#EDF7F1]/70 p-5"
        >
          <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
            <div className="flex items-start gap-3">
              <span
                aria-hidden="true"
                className="mt-0.5 inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-[#D5EEDF] text-[#1F6E4A]"
              >
                <CheckCircle2 className="h-4 w-4" strokeWidth={1.95} />
              </span>
              <div className="max-w-[64ch]">
                <div className="flex flex-wrap items-center gap-2">
                  <h2 className="text-[15px] font-semibold text-[#28352F]">
                    Unaffected control · {timeline.unaffected_control.label}
                  </h2>
                  <span className="inline-flex items-center rounded-full bg-white px-2.5 py-0.5 text-[11px] font-semibold text-[#1F6E4A] ring-1 ring-[#B9DFC8]">
                    {timeline.unaffected_control.status_badge}
                  </span>
                </div>
                <p className="mt-1 text-[13px] leading-relaxed text-[#3D5247]">
                  {timeline.unaffected_control.explanation}
                </p>
                <p className="mt-1 font-mono-data text-[11px] text-[#46564E]">
                  {timeline.unaffected_control.identifier} · Dependencies on corrected fact:{" "}
                  {timeline.unaffected_control.dependency_count}
                </p>
              </div>
            </div>

            {timeline.unaffected_control.replay_decision_id && (
              <button
                type="button"
                onClick={(e) =>
                  onInspectDecision(
                    timeline.unaffected_control!.replay_decision_id!,
                    e.currentTarget
                  )
                }
                className="inline-flex min-h-[38px] shrink-0 items-center justify-center gap-1.5 rounded-[10px] border border-[#B9DFC8] bg-white px-3.5 py-1.5 text-[12px] font-semibold text-[#1F6E4A] transition-colors hover:border-[#1F6E4A]"
              >
                <History className="h-3.5 w-3.5" strokeWidth={1.85} />
                Inspect control record
              </button>
            )}
          </div>
        </section>
      )}

      {/* Downloaded Verified Artifact Preview (Clinical role only) */}
      {artifactError && (
        <div
          role="alert"
          className="rounded-xl border border-[#F0C4C4] bg-[#FDF2F2] p-4 text-[13px] text-[#A63232]"
        >
          {artifactError}
        </div>
      )}
      {downloadedArtifact && (
        <section
          aria-label="Verified artifact download"
          className="animate-reveal rounded-xl border border-[#B9DFC8] bg-white p-5 shadow-[0_1px_2px_rgba(40,53,47,0.04)]"
        >
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[#EFEFE9] pb-3">
            <div className="flex items-center gap-2">
              <FileCheck2 className="h-4 w-4 text-[#1F6E4A]" strokeWidth={1.9} />
              <h3 className="text-[14px] font-semibold text-[#28352F]">
                Verified clinical artifact · {downloadedArtifact.filename}
              </h3>
            </div>
            <span className="rounded-full bg-[#EDF7F1] px-2.5 py-0.5 font-mono-data text-[11px] font-semibold text-[#1F6E4A] ring-1 ring-[#B9DFC8]">
              SHA-256 verified: {downloadedArtifact.sha256.slice(0, 14)}…
            </span>
          </div>
          <pre className="mt-3 max-h-60 overflow-auto rounded-lg border border-[#E3E5DF] bg-[#F7F7F2] p-3 font-mono-data text-[11px] leading-relaxed text-[#28352F]">
            {JSON.stringify(downloadedArtifact.content_json, null, 2)}
          </pre>
        </section>
      )}

      {/* Chronological Linked Event Trail */}
      <section aria-label="Chronological decision events" className="space-y-3">
        <div className="flex flex-wrap items-baseline justify-between gap-2">
          <h2 className="text-[16px] font-semibold text-[#28352F]">
            Chronological evidence &amp; policy trail ({timeline.events.length})
          </h2>
          <p className="text-[12px] text-[#6E7D75]">
            Ordered from earliest record to latest verification; every action re-checks permissions.
          </p>
        </div>

        {timeline.events.length === 0 ? (
          <div className="surface-card rounded-xl p-6 text-center">
            <Clock className="mx-auto h-5 w-5 text-[#6E7D75]" strokeWidth={1.8} />
            <p className="mt-2 text-[14px] font-semibold text-[#28352F]">
              No timeline events recorded for this role yet
            </p>
            <p className="mt-1 text-[13px] text-[#6E7D75]">
              Run an action in the Care workspace to populate verified timeline records.
            </p>
          </div>
        ) : (
          <ol className="relative space-y-3 pl-5 before:absolute before:bottom-3 before:left-[7px] before:top-3 before:w-px before:bg-[#CDDDCF]">
            {timeline.events.map((entry) => {
              const layer = sourceLayerBadge(entry);
              const LayerIcon = layer.icon;
              return (
                <li key={entry.entry_id} className="relative">
                  <span
                    aria-hidden="true"
                    className={`absolute -left-5 top-5 h-3.5 w-3.5 rounded-full border-2 border-white shadow-xs ${
                      entry.tone === "crimson"
                        ? "bg-[#A63232]"
                        : entry.tone === "amber"
                          ? "bg-[#9A5B13]"
                          : entry.tone === "emerald"
                            ? "bg-[#1F6E4A]"
                            : "bg-[#668B76]"
                    }`}
                  />

                  <article className="surface-card rounded-xl p-4 sm:p-5">
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <div className="min-w-0 space-y-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span
                            className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${layer.classes}`}
                          >
                            <LayerIcon className="h-3 w-3 shrink-0" strokeWidth={1.9} />
                            {layer.label}
                          </span>
                          <span className="tabular-nums text-[12px] text-[#6E7D75]">
                            {formatReadableDate(entry.timestamp)} ·{" "}
                            {formatReadableTime(entry.timestamp)}
                          </span>
                        </div>
                        <h3 className="text-[15px] font-semibold text-[#28352F]">{entry.title}</h3>
                      </div>

                      <span
                        className={`inline-flex shrink-0 items-center rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${outcomeToneClasses(entry.tone)}`}
                      >
                        {entry.outcome_label}
                      </span>
                    </div>

                    <p className="mt-1.5 max-w-[68ch] text-[13px] leading-relaxed text-[#53625A]">
                      {entry.summary}
                    </p>

                    <div className="mt-3 flex flex-wrap items-center gap-2">
                      {entry.source_doc_id && onOpenSourceById && (
                        <button
                          type="button"
                          onClick={(e) => onOpenSourceById(entry.source_doc_id!, e.currentTarget)}
                          className="inline-flex min-h-[34px] items-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3 py-1 text-[12px] font-semibold text-[#28352F] transition-colors hover:border-[#34594D] hover:text-[#34594D]"
                        >
                          <FileText className="h-3.5 w-3.5 text-[#34594D]" strokeWidth={1.8} />
                          Read original note
                        </button>
                      )}

                      {entry.replay_decision_id && (
                        <button
                          type="button"
                          onClick={(e) =>
                            onInspectDecision(entry.replay_decision_id!, e.currentTarget)
                          }
                          className="inline-flex min-h-[34px] items-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3 py-1 text-[12px] font-semibold text-[#28352F] transition-colors hover:border-[#34594D] hover:text-[#34594D]"
                        >
                          <History className="h-3.5 w-3.5 text-[#34594D]" strokeWidth={1.8} />
                          {entry.is_historical ? "Inspect historical" : "Inspect record"}
                        </button>
                      )}

                      {entry.artifact_decision_id && onDownloadArtifact && (
                        <button
                          type="button"
                          disabled={downloadingId === entry.artifact_decision_id}
                          onClick={() => handleDownload(entry.artifact_decision_id!)}
                          className="inline-flex min-h-[34px] items-center gap-1.5 rounded-[10px] border border-[#CDDDCF] bg-[#F2F6F2] px-3 py-1 text-[12px] font-semibold text-[#34594D] transition-colors hover:bg-[#E8EFE8] disabled:opacity-60"
                        >
                          {downloadingId === entry.artifact_decision_id ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={2} />
                          ) : (
                            <Download className="h-3.5 w-3.5" strokeWidth={1.85} />
                          )}
                          Verify &amp; open artifact
                        </button>
                      )}
                    </div>

                    <details className="mt-3 rounded-[10px] border border-[#EFEFE9] bg-[#FAFAF7] p-3 text-[12px] text-[#53625A]">
                      <summary className="flex cursor-pointer list-none items-center justify-between font-medium text-[#34594D]">
                        <span>SQL, rule &amp; trace references</span>
                        <ChevronDown className="h-3.5 w-3.5 shrink-0" strokeWidth={1.8} />
                      </summary>
                      <dl className="mt-2.5 space-y-1 border-t border-[#EFEFE9] pt-2.5 font-mono-data text-[11px]">
                        <div>Actor: {entry.actor_label} ({entry.actor_role})</div>
                        <div>Trace status: {entry.trace_note}</div>
                        {entry.sql_ref && <div>SQL reference: {entry.sql_ref}</div>}
                        {entry.rule_ref && <div>Rule / policy: {entry.rule_ref}</div>}
                        {entry.fact_ref && <div>Shared fact: {entry.fact_ref}</div>}
                        {entry.publication_id && (
                          <div>Publication ID: {entry.publication_id}</div>
                        )}
                        {entry.artifact_sha256 && (
                          <div className="break-all">Artifact SHA-256: {entry.artifact_sha256}</div>
                        )}
                      </dl>
                    </details>
                  </article>
                </li>
              );
            })}
          </ol>
        )}
      </section>

      {/* Phase 4: Role-scoped Evidence Quality & Clinical Reference Checks */}
      <EvidenceQualityPanel data={evidenceChecks ?? null} />
    </div>
  );
}
