"use client";

import { useState } from "react";
import {
  AlertTriangle,
  BookOpen,
  CheckCircle2,
  ChevronDown,
  Database,
  Lock,
  SearchCheck,
  ShieldAlert,
} from "lucide-react";
import type { EvidenceChecksView, EvidenceStateItem } from "@/lib/types";

interface EvidenceQualityPanelProps {
  data: EvidenceChecksView | null;
}

const CATEGORIES = [
  { key: "all", label: "All checks" },
  { key: "retrieval_vs_sql", label: "Notes and lab results" },
  { key: "validity", label: "Old or unusable results" },
  { key: "conflict", label: "Conflicting results" },
  { key: "access", label: "Access and availability" },
] as const;

function toneClasses(tone: string) {
  switch (tone) {
    case "emerald":
      return {
        badge: "bg-[#EDF7F1] text-[#1F6E4A] ring-1 ring-[#B9DFC8]",
        border: "border-[#B9DFC8]",
        iconBg: "bg-[#EDF7F1] text-[#1F6E4A]",
        Icon: CheckCircle2,
      };
    case "amber":
      return {
        badge: "bg-[#FDF8EC] text-[#9A5B13] ring-1 ring-[#ECD49E]",
        border: "border-[#ECD49E]",
        iconBg: "bg-[#FDF8EC] text-[#9A5B13]",
        Icon: AlertTriangle,
      };
    case "crimson":
      return {
        badge: "bg-[#FDF2F2] text-[#A63232] ring-1 ring-[#F0C4C4]",
        border: "border-[#F0C4C4]",
        iconBg: "bg-[#FDF2F2] text-[#A63232]",
        Icon: ShieldAlert,
      };
    default:
      return {
        badge: "bg-[#F1F2EC] text-[#53625A] ring-1 ring-[#CBD0C6]",
        border: "border-[#E3E5DF]",
        iconBg: "bg-[#F1F2EC] text-[#53625A]",
        Icon: Database,
      };
  }
}

function plainOutcomeLabel(code: string): string {
  switch (code) {
    case "DISCREPANCY":
      return "Records disagree";
    case "MISSING_IN_RECORD":
      return "Missing result";
    case "PRESENT":
      return "Result on file";
    case "STALE":
      return "Outdated result";
    case "INVALID_EVIDENCE":
      return "Unusable result";
    case "SOURCE_UNAVAILABLE":
      return "System offline";
    case "ACCESS_RESTRICTED":
      return "Access blocked";
    case "NO_PATIENT_ASSERTION":
      return "No personal allergy";
    default:
      return code.replaceAll("_", " ").toLowerCase();
  }
}

function StateCard({
  item,
  scopeBadge,
}: {
  item: EvidenceStateItem;
  scopeBadge?: { label: string; kind: "current" | "example" | "boundary" };
}) {
  const style = toneClasses(item.tone);
  const Icon = style.Icon;
  const scopeClass =
    scopeBadge?.kind === "current"
      ? "bg-[#E8EFE8] text-[#28483E] ring-1 ring-[#CDDDCF]"
      : scopeBadge?.kind === "boundary"
        ? "bg-[#FDF2F2] text-[#A63232] ring-1 ring-[#F0C4C4]"
        : "bg-[#F4F5F0] text-[#53625A] ring-1 ring-[#D9DDD5]";
  const shortSummary = item.policy_note || item.explanation;

  return (
    <article
      className={`rounded-xl border ${style.border} bg-white p-4 shadow-[0_1px_2px_rgba(40,53,47,0.04)]`}
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex items-start gap-2.5">
          <span
            aria-hidden="true"
            className={`mt-0.5 inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg ${style.iconBg}`}
          >
            <Icon className="h-4 w-4" strokeWidth={1.9} />
          </span>
          <div>
            <div className="flex flex-wrap items-center gap-1.5">
              <p className="text-[12px] font-medium text-[#53625A]">{item.label}</p>
              {scopeBadge && (
                <span
                  className={`rounded px-1.5 py-0.5 text-[10.5px] font-semibold ${scopeClass}`}
                >
                  {scopeBadge.label}
                </span>
              )}
            </div>
            <h3 className="mt-0.5 text-[14px] font-semibold leading-snug text-[#28352F]">
              {item.headline}
            </h3>
          </div>
        </div>
        <span
          className={`shrink-0 rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${style.badge}`}
        >
          {plainOutcomeLabel(item.outcome_code)}
        </span>
      </div>

      <p className="mt-2.5 text-[13px] leading-relaxed text-[#46564E]">{shortSummary}</p>

      <details className="mt-3 rounded-lg border border-[#ECEEE8] bg-[#F8F9F6] px-3 py-2 text-[12px] text-[#53625A]">
        <summary className="cursor-pointer select-none font-semibold text-[#34594D] hover:text-[#14533C]">
          View technical details
        </summary>
        <div className="mt-2.5 space-y-2 border-t border-[#E6E8E2] pt-2.5">
          <p className="leading-relaxed text-[#46564E]">{item.explanation}</p>

          {(item.document_search_score !== null ||
            (item.rule_id === "RULE-METFORMIN-EGFR-V1" &&
              item.structured_result_available !== null)) && (
            <div className="flex flex-wrap gap-2 text-[11px] font-semibold">
              {item.document_search_score !== null && (
                <span className="inline-flex items-center gap-1 rounded-md border border-[#E3E5DF] bg-white px-2 py-0.5 font-mono-data text-[#46564E]">
                  <SearchCheck className="h-3 w-3 text-[#34594D]" strokeWidth={1.85} />
                  Search match: {item.document_search_score.toFixed(2)}
                </span>
              )}
              {item.rule_id === "RULE-METFORMIN-EGFR-V1" &&
                item.structured_result_available !== null && (
                  <span
                    className={`inline-flex items-center gap-1 rounded-md px-2 py-0.5 font-mono-data ${
                      item.structured_result_available
                        ? "border border-[#B9DFC8] bg-[#EDF7F1] text-[#1F6E4A]"
                        : "border border-[#ECD49E] bg-[#FDF8EC] text-[#9A5B13]"
                    }`}
                  >
                    <Database className="h-3 w-3" strokeWidth={1.85} />
                    Lab result on file: {item.structured_result_available ? "Yes" : "No"}
                  </span>
                )}
            </div>
          )}

          <p className="font-mono-data text-[11px] text-[#6E7D75]">
            Code: {item.outcome_code}
            {item.rule_id ? ` · Rule: ${item.rule_id}` : ""}
            {item.citation_summary ? ` · Evidence: ${item.citation_summary}` : ""}
          </p>
        </div>
      </details>
    </article>
  );
}

export function EvidenceQualityPanel({ data }: EvidenceQualityPanelProps) {
  const [category, setCategory] = useState<string>("all");

  if (!data) return null;

  const isBilling = data.viewer_role === "billing";
  const visibleItems =
    category === "all"
      ? data.evidence_states
      : data.evidence_states.filter((item) => item.category === category);

  return (
    <section
      aria-label="Evidence quality and reference checks"
      className="surface-card overflow-hidden rounded-xl"
    >
      <div className="flex flex-col gap-3 border-b border-[#E3E5DF] bg-[#F7F7F2] px-5 py-4">
        <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
          <div className="flex items-center gap-2.5">
            <span
              aria-hidden="true"
              className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-[#E8EFE8] text-[#34594D]"
            >
              {isBilling ? (
                <Lock className="h-4 w-4" strokeWidth={1.9} />
              ) : (
                <BookOpen className="h-4 w-4" strokeWidth={1.9} />
              )}
            </span>
            <div>
              <h2 className="text-[16px] font-semibold text-[#28352F]">
                Can we rely on these records?
              </h2>
              <p className="text-[12px] text-[#6E7D75]">
                {isBilling
                  ? "Billing can see whether access was allowed. Medical notes and lab results stay private."
                  : "Check for missing, outdated or conflicting information. A close match in a search cannot replace a lab result."}
              </p>
            </div>
          </div>
          {!isBilling && (
            <span className="self-start rounded-full bg-[#E8EFE8] px-2.5 py-0.5 text-[11px] font-semibold text-[#34594D] ring-1 ring-[#CDDDCF] sm:self-center">
              Lab window: {data.demo_freshness_window_days} days
            </span>
          )}
        </div>
      </div>

      <div className="space-y-5 p-5">
        {data.live_patient_assessment && (
          <div className="space-y-2" data-testid="current-chart-assessment">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3 className="text-[13px] font-semibold text-[#28352F]">
                This patient’s record · {data.patient.full_name} ({data.patient.patient_id})
              </h3>
              <span className="text-[12px] text-[#53625A]">
                Based on what your team can see right now
              </span>
            </div>
            <StateCard
              item={data.live_patient_assessment}
              scopeBadge={{ label: "Current chart", kind: "current" }}
            />
          </div>
        )}

        {isBilling ? (
          <div className="space-y-2.5" data-testid="evidence-check-examples">
            <h3 className="text-[13px] font-semibold text-[#28352F]">What your role can see</h3>
            <div className="grid gap-3.5 md:grid-cols-2">
              {visibleItems.map((item) => (
                <StateCard
                  key={item.state_key}
                  item={item}
                  scopeBadge={{ label: "Access check", kind: "boundary" }}
                />
              ))}
            </div>
          </div>
        ) : (
          <details
            className="rounded-xl border border-[#E3E5DF] bg-[#F7F8F5] px-4 py-3"
            data-testid="evidence-check-examples"
          >
            <summary className="flex cursor-pointer list-none items-center justify-between gap-2 text-[13px] font-semibold text-[#1E2924] hover:text-[#14533C]">
              <span>
                Practice examples — how ChartLock handles edge cases ({data.evidence_states.length})
                <span className="ml-2 font-normal text-[#6E7D75]">
                  (Separate from {data.patient.full_name}&rsquo;s chart)
                </span>
              </span>
              <ChevronDown className="h-4 w-4 shrink-0 text-[#53625A]" strokeWidth={1.85} />
            </summary>

            <div className="mt-4 space-y-3 border-t border-[#E3E5DF] pt-3">
              {data.evidence_states.length > 1 && (
                <div
                  role="tablist"
                  aria-label="Filter evidence quality states"
                  className="flex flex-wrap gap-1.5"
                >
                  {CATEGORIES.map((cat) => {
                    const active = category === cat.key;
                    return (
                      <button
                        key={cat.key}
                        type="button"
                        role="tab"
                        aria-selected={active}
                        onClick={() => setCategory(cat.key)}
                        className={`min-h-[32px] whitespace-nowrap rounded-[8px] px-2.5 py-1 text-[12px] font-semibold transition-colors ${
                          active
                            ? "bg-white text-[#14533C] shadow-[0_1px_2px_rgba(40,53,47,0.08)] ring-1 ring-[#CDDDCF]"
                            : "text-[#53625A] hover:bg-white/70 hover:text-[#28352F]"
                        }`}
                      >
                        {cat.label}
                      </button>
                    );
                  })}
                </div>
              )}

              <div className="grid gap-3.5 md:grid-cols-2">
                {visibleItems.map((item) => (
                  <StateCard
                    key={item.state_key}
                    item={item}
                    scopeBadge={{ label: "Example check", kind: "example" }}
                  />
                ))}
              </div>
            </div>
          </details>
        )}

        {data.references.length > 0 && (
          <details className="rounded-xl border border-[#E3E5DF] bg-[#FAFAF7] p-4 text-[13px] text-[#46564E]">
            <summary className="flex cursor-pointer list-none items-center justify-between font-semibold text-[#28352F]">
              <span>
                Sources used for these checks ({data.references.length})
              </span>
              <ChevronDown className="h-4 w-4 shrink-0 text-[#53625A]" strokeWidth={1.85} />
            </summary>
            <div className="mt-3 space-y-3 border-t border-[#E3E5DF] pt-3">
              {data.references.map((ref) => (
                <div
                  key={ref.reference_id}
                  className="rounded-lg border border-[#EFEFE9] bg-white p-3.5"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="font-semibold text-[#28352F]">{ref.title}</span>
                    <span className="rounded bg-[#E8EFE8] px-2 py-0.5 font-mono-data text-[11px] font-semibold text-[#34594D]">
                      {ref.rule_id} · rev {ref.revision}
                    </span>
                  </div>
                  <p className="mt-1.5 text-[12.5px] leading-relaxed text-[#46564E]">
                    “{ref.verified_excerpt}”
                  </p>
                  <p className="mt-1.5 text-[12px] text-[#53625A]">{ref.policy_distinction}</p>
                  <p className="mt-1 break-all font-mono-data text-[11px] text-[#6E7D75]">
                    {ref.reference_id} · SHA-256: {ref.excerpt_sha256.slice(0, 24)}…
                  </p>
                </div>
              ))}
            </div>
          </details>
        )}
      </div>
    </section>
  );
}
