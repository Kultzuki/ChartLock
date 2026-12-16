"use client";

import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  Clock,
  GitBranch,
  History,
  Info,
  ShieldAlert,
} from "lucide-react";
import type { WhatChangedSummary } from "@/lib/types";

interface WhatChangedCardProps {
  summary: WhatChangedSummary;
  onInspectDecision: (decisionId: string, triggerEl: HTMLButtonElement | null) => void;
  onSwitchToBilling?: () => void;
  onOpenTimeline?: () => void;
}

function getToneClasses(tone: string): string {
  switch (tone) {
    case "withdrawn":
    case "outdated":
      return "bg-[#FDF2F2] text-[#A63232] ring-1 ring-[#F0C4C4]";
    case "pending":
      return "bg-[#FDF8EC] text-[#9A5B13] ring-1 ring-[#ECD49E]";
    case "updated":
    case "unchanged":
      return "bg-[#EDF7F1] text-[#1F6E4A] ring-1 ring-[#B9DFC8]";
    default:
      return "bg-[#F1F2EC] text-[#53625A] ring-1 ring-[#E3E5DF]";
  }
}

function getToneIcon(tone: string) {
  switch (tone) {
    case "withdrawn":
    case "outdated":
      return AlertTriangle;
    case "pending":
      return Clock;
    case "updated":
    case "unchanged":
      return CheckCircle2;
    default:
      return History;
  }
}

export function WhatChangedCard({
  summary,
  onInspectDecision,
  onSwitchToBilling,
  onOpenTimeline,
}: WhatChangedCardProps) {
  if (!summary.has_correction || summary.rows.length === 0) return null;

  return (
    <section
      aria-label="What changed after correction"
      className="animate-reveal overflow-hidden rounded-xl border border-[#CBD0C6] bg-white shadow-[0_1px_2px_rgba(40,53,47,0.04)]"
    >
      {/* Header */}
      <div className="flex flex-col gap-3 border-b border-[#E3E5DF] bg-[#F7F7F2] px-5 py-4 sm:flex-row sm:items-center sm:justify-between">
        <div className="flex items-start gap-2.5">
          <span
            aria-hidden="true"
            className="mt-0.5 inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-[#E8EFE8] text-[#34594D]"
          >
            <GitBranch className="h-4 w-4" strokeWidth={1.9} />
          </span>
          <div>
            <h2 className="text-[17px] font-semibold tracking-[-0.015em] text-[#28352F]">
              What changed?
            </h2>
            <p className="mt-0.5 max-w-[60ch] text-[13px] leading-relaxed text-[#53625A]">
              {summary.next_action_summary}
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2 self-start sm:self-center">
          <span className="inline-flex shrink-0 items-center gap-1.5 rounded-full bg-white px-3 py-1 text-[12px] font-semibold text-[#34594D] ring-1 ring-[#CDDDCF]">
            Next: {summary.next_actor}
          </span>
          {onOpenTimeline && (
            <button
              type="button"
              onClick={onOpenTimeline}
              className="inline-flex min-h-[32px] items-center gap-1 rounded-[9px] border border-[#CBD0C6] bg-white px-2.5 py-1 text-[12px] font-semibold text-[#28352F] transition-colors hover:border-[#34594D] hover:text-[#34594D]"
            >
              Full timeline
              <ArrowRight className="h-3 w-3" strokeWidth={1.85} />
            </button>
          )}
        </div>
      </div>

      {/* Desktop / Tablet Structured Comparison Table */}
      <div className="hidden overflow-x-auto md:block">
        <table className="w-full border-collapse text-left text-[13px]">
          <thead>
            <tr className="border-b border-[#EFEFE9] bg-[#FAFAF7] text-[12px] font-semibold text-[#6E7D75]">
              <th scope="col" className="px-5 py-2.5">
                Record or decision
              </th>
              <th scope="col" className="px-4 py-2.5">
                Before correction
              </th>
              <th scope="col" className="px-4 py-2.5">
                After correction
              </th>
              <th scope="col" className="px-5 py-2.5 text-right">
                History
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-[#EFEFE9]">
            {summary.rows.map((row) => {
              const ToneIcon = getToneIcon(row.state_tone);
              return (
                <tr key={row.item_key} className="align-top transition-colors hover:bg-[#FAFAF7]/70">
                  <td className="px-5 py-3.5">
                    <div className="font-semibold text-[#28352F]">{row.label}</div>
                    <p className="mt-0.5 max-w-[44ch] text-[12px] leading-relaxed text-[#6E7D75]">
                      {row.detail}
                    </p>
                  </td>
                  <td className="whitespace-nowrap px-4 py-3.5 font-medium text-[#53625A]">
                    {row.before_status}
                  </td>
                  <td className="whitespace-nowrap px-4 py-3.5">
                    <span
                      className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[12px] font-semibold ${getToneClasses(row.state_tone)}`}
                    >
                      <ToneIcon className="h-3.5 w-3.5 shrink-0" strokeWidth={1.85} />
                      {row.after_status}
                    </span>
                  </td>
                  <td className="whitespace-nowrap px-5 py-3.5 text-right">
                    {row.replayable && row.decision_id ? (
                      <button
                        type="button"
                        onClick={(e) => onInspectDecision(row.decision_id!, e.currentTarget)}
                        className="inline-flex min-h-[34px] items-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3 py-1 text-[12px] font-semibold text-[#28352F] transition-colors hover:border-[#34594D] hover:bg-[#F7F7F2] hover:text-[#34594D]"
                      >
                        <History className="h-3.5 w-3.5 text-[#34594D]" strokeWidth={1.8} />
                        {row.state_tone === "outdated" ? "Inspect historical" : "Inspect record"}
                      </button>
                    ) : row.item_key === "billing_claim" && onSwitchToBilling ? (
                      <button
                        type="button"
                        onClick={onSwitchToBilling}
                        className="inline-flex min-h-[34px] items-center gap-1 rounded-[10px] border border-[#CBD0C6] bg-white px-3 py-1 text-[12px] font-medium text-[#53625A] transition-colors hover:border-[#34594D] hover:text-[#34594D]"
                      >
                        View in Billing
                        <ArrowRight className="h-3 w-3" strokeWidth={1.8} />
                      </button>
                    ) : (
                      <span className="text-[12px] text-[#6E7D75]">—</span>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>

      {/* Mobile Compact Stacked List (Zero horizontal overflow at 390px / 360px) */}
      <ul className="divide-y divide-[#EFEFE9] md:hidden">
        {summary.rows.map((row) => {
          const ToneIcon = getToneIcon(row.state_tone);
          return (
            <li key={row.item_key} className="space-y-2 px-4 py-3.5">
              <div className="flex flex-wrap items-start justify-between gap-2">
                <span className="text-[14px] font-semibold text-[#28352F]">{row.label}</span>
                <span
                  className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${getToneClasses(row.state_tone)}`}
                >
                  <ToneIcon className="h-3 w-3 shrink-0" strokeWidth={1.85} />
                  {row.after_status}
                </span>
              </div>
              <div className="flex items-center gap-2 text-[12px] text-[#53625A]">
                <span className="text-[#6E7D75]">Before:</span>
                <span className="font-medium">{row.before_status}</span>
              </div>
              <p className="text-[12px] leading-relaxed text-[#6E7D75]">{row.detail}</p>
              {row.replayable && row.decision_id && (
                <button
                  type="button"
                  onClick={(e) => onInspectDecision(row.decision_id!, e.currentTarget)}
                  className="inline-flex min-h-[38px] w-full items-center justify-center gap-1.5 rounded-[10px] border border-[#CBD0C6] bg-white px-3 py-1.5 text-[12px] font-semibold text-[#28352F] hover:border-[#34594D] hover:text-[#34594D]"
                >
                  <History className="h-3.5 w-3.5 text-[#34594D]" strokeWidth={1.8} />
                  {row.state_tone === "outdated" ? "Inspect historical" : "Inspect record"}
                </button>
              )}
              {row.item_key === "billing_claim" && onSwitchToBilling && (
                <button
                  type="button"
                  onClick={onSwitchToBilling}
                  className="inline-flex min-h-[38px] w-full items-center justify-center gap-1 rounded-[10px] border border-[#CBD0C6] bg-white px-3 py-1.5 text-[12px] font-medium text-[#53625A] hover:border-[#34594D] hover:text-[#34594D]"
                >
                  View in Billing
                  <ArrowRight className="h-3.5 w-3.5" strokeWidth={1.8} />
                </button>
              )}
            </li>
          );
        })}
      </ul>

      {/* Explicit Clinical Safety Notice */}
      <div className="flex items-start gap-2.5 border-t border-[#ECD49E] bg-[#FDF8EC] px-5 py-3 text-[13px] leading-relaxed text-[#7D490E]">
        <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-[#9A5B13]" strokeWidth={1.9} />
        <p>
          <strong className="font-semibold text-[#28352F]">Clinical caution: </strong>
          {summary.safety_notice}
        </p>
      </div>

      {/* Subtle Family-Privacy Guarantee Note */}
      <div className="flex items-start gap-2 border-t border-[#EFEFE9] bg-[#FAFAF7] px-5 py-2.5 text-[12px] text-[#6E7D75]">
        <Info className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#668B76]" strokeWidth={1.8} />
        <span>
          Family-member details and clinician signature remain clinical-only and are never shared
          with Pharmacy or Billing.
        </span>
      </div>
    </section>
  );
}
