"use client";

import { useEffect, useRef } from "react";
import { ChevronDown, History, ShieldCheck, X } from "lucide-react";
import type { AuditEventView, Role, RuntimeMode } from "@/lib/types";
import { describeAuditEvent, formatReadableTime, formatRoleLabel } from "@/lib/format";

interface ActivityDrawerProps {
  open: boolean;
  events: AuditEventView[];
  role: Role;
  mode: RuntimeMode;
  patientName?: string;
  onClose: () => void;
}

const TONE_CLASSES: Record<"emerald" | "amber" | "crimson" | "neutral", string> = {
  emerald: "bg-[#EDF7F1] text-[#1F6E4A] ring-1 ring-[#B9DFC8]",
  amber: "bg-[#FDF8EC] text-[#9A5B13] ring-1 ring-[#ECD49E]",
  crimson: "bg-[#FDF2F2] text-[#A63232] ring-1 ring-[#F0C4C4]",
  neutral: "bg-[#F1F2EC] text-[#53625A] ring-1 ring-[#E3E5DF]",
};

export function ActivityDrawer({
  open,
  events,
  role,
  mode,
  patientName,
  onClose,
}: ActivityDrawerProps) {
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

  return (
    <div
      className="animate-backdrop fixed inset-0 z-50 flex justify-end bg-[#1F2B25]/40 lg:top-[57px] lg:z-30"
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="activity-drawer-title"
        onClick={(e) => e.stopPropagation()}
        className="animate-drawer flex h-full w-full flex-col border-l border-[#E3E5DF] bg-white shadow-[0_24px_60px_-12px_rgba(40,53,47,0.24)] sm:max-w-[500px]"
      >
        {/* Header */}
        <div className="flex items-start justify-between gap-4 border-b border-[#E3E5DF] bg-[#F7F7F2] px-5 py-4 sm:px-6">
          <div>
            <div className="flex items-center gap-2 text-[13px] font-medium text-[#34594D]">
              <History className="h-4 w-4 shrink-0" strokeWidth={1.75} />
              <span>{formatRoleLabel(role)} view</span>
            </div>
            <h2
              id="activity-drawer-title"
              className="mt-1 text-[17px] font-semibold tracking-[-0.015em] text-[#28352F]"
            >
              Activity history
            </h2>
            <p className="mt-0.5 text-[13px] text-[#6E7D75]">
              A plain-language log of what happened on {patientName ?? "this patient"}’s case. You
              only see actions that {formatRoleLabel(role)} staff are allowed to view.
            </p>
          </div>
          <button
            ref={closeBtnRef}
            type="button"
            onClick={onClose}
            aria-label="Close activity history"
            className="inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-[10px] border border-[#E3E5DF] bg-white text-[#53625A] transition-colors hover:bg-[#F1F2EC] hover:text-[#28352F]"
          >
            <X className="h-4 w-4" strokeWidth={1.8} />
          </button>
        </div>

        {/* Event List */}
        <div className="flex-1 overflow-y-auto px-5 py-5 sm:px-6">
          {events.length === 0 ? (
            <div className="rounded-xl border border-[#E3E5DF] bg-[#F7F7F2] p-6 text-center">
              <p className="text-[14px] font-medium text-[#28352F]">No activity recorded yet</p>
              <p className="mt-1 text-[13px] text-[#6E7D75]">
                Actions taken in this role will appear here in order, from newest to oldest.
              </p>
            </div>
          ) : (
            <ol className="space-y-2.5" aria-label="Authorized activity timeline">
              {events.slice(0, 20).map((ev) => {
                const info = describeAuditEvent(ev);
                return (
                  <li
                    key={ev.event_id}
                    className="rounded-xl border border-[#E3E5DF] bg-white p-4"
                  >
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <p className="text-[14px] font-semibold leading-snug text-[#28352F]">
                        {info.title}
                      </p>
                      <span
                        className={`inline-flex shrink-0 items-center rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${TONE_CLASSES[info.tone]}`}
                      >
                        {info.outcomeLabel}
                      </span>
                    </div>

                    <p className="mt-1 text-[13px] text-[#53625A]">
                      {info.actorLabel} ·{" "}
                      <span className="tabular-nums text-[#6E7D75]">
                        {formatReadableTime(ev.created_at)}
                      </span>
                    </p>

                    <details className="mt-2.5 text-[12px] text-[#6E7D75]">
                      <summary className="inline-flex cursor-pointer list-none items-center gap-1 font-medium text-[#34594D] hover:underline">
                        <span>Details</span>
                        <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.8} />
                      </summary>
                      <div className="mt-2.5 space-y-2.5 rounded-lg border border-[#EFEFE9] bg-[#F7F7F2] p-3 text-[12px] leading-relaxed text-[#53625A]">
                        <p className="text-[#28352F]">{info.plainExplanation}</p>

                        <dl className="space-y-1.5 border-t border-[#E3E5DF] pt-2">
                          <div className="flex flex-wrap justify-between gap-2">
                            <dt className="text-[#6E7D75]">Who did this</dt>
                            <dd className="font-medium text-[#28352F]">{info.actorWithRole}</dd>
                          </div>
                          <div className="flex flex-wrap justify-between gap-2">
                            <dt className="text-[#6E7D75]">Outcome</dt>
                            <dd className="text-[#28352F]">{info.outcomeExplanation}</dd>
                          </div>
                          <div className="flex flex-wrap justify-between gap-2">
                            <dt className="text-[#6E7D75]">Where recorded</dt>
                            <dd className="text-[#28352F]">
                              {info.isProviderTrace
                                ? "External cloud trace recorded"
                                : "Local sample demo (no external cloud trace)"}
                            </dd>
                          </div>
                          {ev.meko_conversation_id && (
                            <div className="flex flex-wrap justify-between gap-2">
                              <dt className="text-[#6E7D75]">Check reference</dt>
                              <dd className="truncate font-mono-data text-[11px] text-[#53625A]">
                                {ev.meko_conversation_id}
                              </dd>
                            </div>
                          )}
                        </dl>
                      </div>
                    </details>
                  </li>
                );
              })}
            </ol>
          )}
        </div>

        {/* Footer Policy Note */}
        <div className="border-t border-[#E3E5DF] bg-[#F7F7F2] px-5 py-3.5 pb-[max(0.875rem,env(safe-area-inset-bottom))] sm:px-6">
          <div className="flex items-start gap-2.5 text-[12px] leading-relaxed text-[#53625A]">
            <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-[#34594D]" strokeWidth={1.75} />
            <span>
              {mode === "fixture"
                ? "Running in local sample demo mode. Privacy boundaries are enforced by ChartLock’s server rules under a single-account setup."
                : "Privacy boundaries are enforced by ChartLock’s server rules. Only events permitted for this role are shown."}
            </span>
          </div>
        </div>
      </div>
    </div>
  );
}
