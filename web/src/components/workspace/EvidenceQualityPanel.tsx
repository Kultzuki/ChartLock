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
  { key: "all", label: "All states" },
  { key: "retrieval_vs_sql", label: "Retrieval vs SQL (E07/E08)" },
  { key: "validity", label: "Stale & Invalid" },
  { key: "conflict", label: "Conflict" },
  { key: "access", label: "Access & Source" },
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

function StateCard({ item }: { item: EvidenceStateItem }) {
  const style = toneClasses(item.tone);
  const Icon = style.Icon;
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
            <p className="text-[12px] font-medium text-[#53625A]">{item.label}</p>
            <h3 className="mt-0.5 text-[14px] font-semibold leading-snug text-[#28352F]">
              {item.headline}
            </h3>
          </div>
        </div>
        <span
          className={`shrink-0 rounded-full px-2.5 py-0.5 font-mono-data text-[11px] font-semibold ${style.badge}`}
        >
          {item.outcome_code}
        </span>
      </div>

      <p className="mt-2.5 text-[13px] leading-relaxed text-[#46564E]">{item.explanation}</p>

      {(item.document_search_score !== null ||
        (item.rule_id === "RULE-METFORMIN-EGFR-V1" &&
          item.structured_result_available !== null)) && (
        <div className="mt-3 flex flex-wrap gap-2 text-[11px] font-semibold">
          {item.document_search_score !== null && (
            <span className="inline-flex items-center gap-1 rounded-md border border-[#E3E5DF] bg-[#F7F7F2] px-2 py-0.5 font-mono-data text-[#46564E]">
              <SearchCheck className="h-3 w-3 text-[#34594D]" strokeWidth={1.85} />
              Document score: {item.document_search_score.toFixed(2)}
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
                Structured SQL lab: {item.structured_result_available ? "Present" : "Absent"}
              </span>
            )}
        </div>
      )}

      {item.policy_note && (
        <p className="mt-2.5 rounded-lg bg-[#F7F7F2] px-3 py-2 text-[12px] leading-relaxed text-[#53625A]">
          {item.policy_note}
        </p>
      )}

      {item.citation_summary && (
        <p className="mt-2 font-mono-data text-[11px] text-[#6E7D75]">
          Evidence: {item.citation_summary} · Rule: {item.rule_id}
        </p>
      )}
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
                Evidence quality &amp; clinical reference checks
              </h2>
              <p className="text-[12px] text-[#6E7D75]">
                {isBilling
                  ? "Billing sessions see only role-boundary status; clinical and laboratory records stay restricted."
                  : "Distinguishes missing records, stale or invalid labs, conflicts, source failures, and access blocks — never confusing search scores with patient data."}
              </p>
            </div>
          </div>
          {!isBilling && (
            <span className="self-start rounded-full bg-[#E8EFE8] px-2.5 py-0.5 font-mono-data text-[11px] font-semibold text-[#34594D] ring-1 ring-[#CDDDCF] sm:self-center">
              {data.demo_freshness_policy_id} ({data.demo_freshness_window_days}d fixture policy)
            </span>
          )}
        </div>

        {!isBilling && data.evidence_states.length > 1 && (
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
                  className={`min-h-[34px] whitespace-nowrap rounded-[8px] px-2.5 py-1 text-[12px] font-semibold transition-colors ${
                    active
                      ? "bg-white text-[#34594D] shadow-[0_1px_2px_rgba(40,53,47,0.08)] ring-1 ring-[#CDDDCF]"
                      : "text-[#53625A] hover:bg-white/70 hover:text-[#28352F]"
                  }`}
                >
                  {cat.label}
                </button>
              );
            })}
          </div>
        )}
      </div>

      <div className="space-y-4 p-5">
        {data.live_patient_assessment && (
          <div className="space-y-2">
            <h3 className="text-[12px] font-semibold uppercase tracking-[0.04em] text-[#53625A]">
              Live chart assessment · {data.patient.full_name} ({data.patient.patient_id})
            </h3>
            <StateCard item={data.live_patient_assessment} />
          </div>
        )}

        <div className="grid gap-3.5 md:grid-cols-2">
          {visibleItems.map((item) => (
            <StateCard key={item.state_key} item={item} />
          ))}
        </div>

        {data.references.length > 0 && (
          <details className="rounded-xl border border-[#E3E5DF] bg-[#FAFAF7] p-4 text-[13px] text-[#46564E]">
            <summary className="flex cursor-pointer list-none items-center justify-between font-semibold text-[#28352F]">
              <span>
                Reviewed primary references &amp; hashes ({data.references.length})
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
