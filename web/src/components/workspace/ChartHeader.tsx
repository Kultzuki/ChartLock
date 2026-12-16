"use client";

import { useEffect, useRef, useState } from "react";
import {
  FileText,
  History,
  Info,
  MoreHorizontal,
  Pill,
  Receipt,
  RotateCcw,
  ShieldCheck,
  X,
} from "lucide-react";
import type { AuthenticatedPrincipal, HealthStatus, Role } from "@/lib/types";
import { formatRoleLabel } from "@/lib/format";

interface ChartHeaderProps {
  principal: AuthenticatedPrincipal | null;
  health: HealthStatus | null;
  activityCount: number;
  switchingRole: boolean;
  resetting: boolean;
  onSwitchSession: (username: string) => void;
  onOpenActivity: () => void;
  onResetFixture: () => void;
}

const DEMO_SESSIONS: {
  username: string;
  label: string;
  role: Role;
  icon: typeof FileText;
}[] = [
  { username: "clinician_1", label: "Clinical", role: "clinical", icon: FileText },
  { username: "pharmacist_1", label: "Pharmacy", role: "pharmacy", icon: Pill },
  { username: "billing_1", label: "Billing", role: "billing", icon: Receipt },
];

export function ChartHeader({
  principal,
  health,
  activityCount,
  switchingRole,
  resetting,
  onSwitchSession,
  onOpenActivity,
  onResetFixture,
}: ChartHeaderProps) {
  const mode = health?.mode ?? "fixture";
  const [menuOpen, setMenuOpen] = useState(false);
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [confirmResetOpen, setConfirmResetOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);
  const menuButtonRef = useRef<HTMLButtonElement>(null);

  const canReset =
    mode === "fixture" &&
    principal?.role === "clinical" &&
    Boolean(principal.can_approve_disclosure);

  useEffect(() => {
    if (!menuOpen) return;
    const onPointerDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setMenuOpen(false);
        menuButtonRef.current?.focus();
      }
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [menuOpen]);

  useEffect(() => {
    if (!detailsOpen && !confirmResetOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setDetailsOpen(false);
        setConfirmResetOpen(false);
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [detailsOpen, confirmResetOpen]);

  return (
    <>
      <header className="relative z-40 border-b border-[#E3E5DF] bg-white/95 backdrop-blur-xs lg:sticky lg:top-0">
        <div className="mx-auto flex max-w-[1080px] flex-col gap-2.5 px-4 py-2.5 sm:px-6 lg:flex-row lg:items-center lg:justify-between lg:gap-6 lg:px-8">
          {/* Row 1 on mobile/tablet: Brand + Utility actions */}
          <div className="flex items-center justify-between gap-3 lg:justify-start">
            <div className="flex min-w-0 items-center gap-3.5">
              <div className="flex items-center gap-2">
                <span
                  className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-[#34594D] text-white"
                  aria-hidden="true"
                >
                  <ShieldCheck className="h-4 w-4" strokeWidth={1.85} />
                </span>
                <span className="text-[15px] font-semibold tracking-[-0.015em] text-[#28352F]">
                  ChartLock
                </span>
              </div>

              {principal && (
                <>
                  <span className="hidden h-4 w-px bg-[#E3E5DF] sm:inline-block" aria-hidden="true" />
                  <div className="hidden min-w-0 items-center gap-2 sm:flex">
                    <span className="truncate text-[13px] font-medium text-[#53625A]">
                      {principal.display_name}
                    </span>
                    <span className="rounded-md bg-[#F1F2EC] px-2 py-0.5 text-[11px] font-medium text-[#53625A]">
                      {formatRoleLabel(principal.role)}
                    </span>
                  </div>
                </>
              )}
            </div>

            {/* Mobile/Tablet Utility Buttons */}
            <div className="flex items-center gap-1.5 lg:hidden">
              <button
                type="button"
                onClick={onOpenActivity}
                className="inline-flex min-h-[38px] items-center gap-1.5 rounded-[10px] border border-[#E3E5DF] bg-white px-3 py-1.5 text-[13px] font-medium text-[#28352F] transition-colors duration-150 hover:bg-[#F7F7F2]"
              >
                <History className="h-3.5 w-3.5 shrink-0 text-[#53625A]" strokeWidth={1.75} />
                <span>Activity</span>
                {activityCount > 0 && (
                  <span className="ml-0.5 inline-flex min-w-[18px] items-center justify-center rounded-full bg-[#E8EFE8] px-1.5 py-0.5 text-[11px] font-semibold tabular-nums text-[#34594D]">
                    {activityCount}
                  </span>
                )}
              </button>

              <button
                type="button"
                aria-label="Demo options"
                aria-haspopup="menu"
                aria-expanded={menuOpen}
                onClick={() => setMenuOpen((prev) => !prev)}
                className="inline-flex h-[38px] w-[38px] items-center justify-center rounded-[10px] border border-[#E3E5DF] bg-white text-[#53625A] transition-colors duration-150 hover:bg-[#F7F7F2] hover:text-[#28352F]"
              >
                <MoreHorizontal className="h-4 w-4" strokeWidth={1.85} />
              </button>
            </div>
          </div>

          {/* Right Controls on Desktop / Row 2 Role Switcher on Mobile */}
          <div className="flex items-center gap-2.5">
            {mode === "fixture" && (
              <div className="flex w-full items-center gap-2.5 lg:w-auto">
                <span className="hidden text-[12px] font-medium text-[#6E7D75] md:inline">
                  View demo as
                </span>
                <nav
                  aria-label="View demo as"
                  className="grid w-full grid-cols-3 items-center rounded-[10px] border border-[#E3E5DF] bg-[#F1F2EC] p-0.5 lg:inline-flex lg:w-auto"
                >
                  {DEMO_SESSIONS.map((s) => {
                    const Icon = s.icon;
                    const active = principal?.role === s.role;
                    return (
                      <button
                        key={s.username}
                        type="button"
                        disabled={switchingRole}
                        onClick={() => onSwitchSession(s.username)}
                        aria-pressed={active}
                        className={`inline-flex min-h-[34px] items-center justify-center gap-1.5 rounded-[8px] px-2.5 py-1 text-[12px] font-medium transition-colors duration-150 sm:px-3 sm:text-[13px] ${
                          active
                            ? "bg-white text-[#28352F] shadow-[0_1px_2px_rgba(40,53,47,0.08)] ring-1 ring-[#DCE0D8]"
                            : "text-[#63726A] hover:text-[#28352F]"
                        } disabled:opacity-60`}
                      >
                        <Icon
                          className={`h-3.5 w-3.5 shrink-0 ${active ? "text-[#34594D]" : "text-[#7A8981]"}`}
                          strokeWidth={1.75}
                        />
                        <span>{s.label}</span>
                      </button>
                    );
                  })}
                </nav>
              </div>
            )}

            {/* Desktop Utility Buttons */}
            <button
              type="button"
              onClick={onOpenActivity}
              className="hidden min-h-[36px] items-center gap-1.5 rounded-[10px] border border-[#E3E5DF] bg-white px-3 py-1.5 text-[13px] font-medium text-[#28352F] transition-colors duration-150 hover:bg-[#F7F7F2] lg:inline-flex"
            >
              <History className="h-3.5 w-3.5 shrink-0 text-[#53625A]" strokeWidth={1.75} />
              <span>Activity</span>
              {activityCount > 0 && (
                <span className="ml-0.5 inline-flex min-w-[18px] items-center justify-center rounded-full bg-[#E8EFE8] px-1.5 py-0.5 text-[11px] font-semibold tabular-nums text-[#34594D]">
                  {activityCount}
                </span>
              )}
            </button>

            <div className="relative" ref={menuRef}>
              <button
                ref={menuButtonRef}
                type="button"
                aria-label="Demo options"
                aria-haspopup="menu"
                aria-expanded={menuOpen}
                onClick={() => setMenuOpen((prev) => !prev)}
                className="hidden h-[36px] w-[36px] items-center justify-center rounded-[10px] border border-[#E3E5DF] bg-white text-[#53625A] transition-colors duration-150 hover:bg-[#F7F7F2] hover:text-[#28352F] lg:inline-flex"
              >
                <MoreHorizontal className="h-4 w-4" strokeWidth={1.85} />
              </button>

              {menuOpen && (
                <div
                  role="menu"
                  aria-label="Demo options"
                  className="animate-reveal fixed right-4 top-[54px] z-50 w-60 rounded-xl border border-[#E3E5DF] bg-white p-1.5 text-[#28352F] shadow-[0_12px_32px_-8px_rgba(40,53,47,0.18)] lg:absolute lg:right-0 lg:top-auto lg:mt-2"
                >
                  <div className="border-b border-[#EFEFE9] px-3 py-2 text-[12px] text-[#6E7D75]">
                    <div className="font-semibold text-[#28352F]">
                      {mode === "fixture"
                        ? "Sample demo mode"
                        : mode === "integration"
                          ? "Integration mode"
                          : "Live mode"}
                    </div>
                    <div className="mt-0.5">
                      {principal
                        ? `${principal.display_name} · ${formatRoleLabel(principal.role)}`
                        : "Checking session…"}
                    </div>
                  </div>

                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setMenuOpen(false);
                      setDetailsOpen(true);
                    }}
                    className="mt-1 flex min-h-[38px] w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left text-[13px] font-medium text-[#28352F] transition-colors hover:bg-[#F7F7F2]"
                  >
                    <Info className="h-4 w-4 text-[#34594D]" strokeWidth={1.75} />
                    Demo details &amp; policy
                  </button>

                  {canReset && (
                    <button
                      type="button"
                      role="menuitem"
                      disabled={resetting}
                      onClick={() => {
                        setMenuOpen(false);
                        setConfirmResetOpen(true);
                      }}
                      className="flex min-h-[38px] w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left text-[13px] font-medium text-[#A63232] transition-colors hover:bg-[#FDF2F2] disabled:opacity-50"
                    >
                      <RotateCcw className="h-4 w-4" strokeWidth={1.75} />
                      {resetting ? "Restarting demo…" : "Restart demo"}
                    </button>
                  )}
                </div>
              )}
            </div>
          </div>
        </div>
      </header>

      {/* Demo Details Dialog */}
      {detailsOpen && (
        <div
          className="animate-backdrop fixed inset-0 z-50 flex items-center justify-center bg-[#1F2B25]/40 p-4"
          onClick={() => setDetailsOpen(false)}
        >
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby="demo-details-title"
            onClick={(e) => e.stopPropagation()}
            className="animate-reveal w-full max-w-md rounded-xl border border-[#E3E5DF] bg-white p-6 shadow-[0_20px_48px_-12px_rgba(40,53,47,0.22)]"
          >
            <div className="flex items-start justify-between gap-4">
              <div>
                <h2 id="demo-details-title" className="text-[17px] font-semibold text-[#28352F]">
                  Demo details &amp; privacy policy
                </h2>
                <p className="mt-1 text-[13px] text-[#6E7D75]">
                  Fictional patient records for local demonstration only.
                </p>
              </div>
              <button
                type="button"
                aria-label="Close demo details"
                onClick={() => setDetailsOpen(false)}
                className="inline-flex h-9 w-9 items-center justify-center rounded-lg text-[#6E7D75] hover:bg-[#F7F7F2] hover:text-[#28352F]"
              >
                <X className="h-4 w-4" strokeWidth={1.75} />
              </button>
            </div>

            <dl className="mt-4 space-y-2.5 rounded-[10px] border border-[#E3E5DF] bg-[#F7F7F2] p-4 text-[13px]">
              <div className="flex justify-between gap-4">
                <dt className="text-[#6E7D75]">Environment</dt>
                <dd className="font-medium capitalize text-[#28352F]">
                  {mode === "fixture" ? "Local sample fixture" : mode}
                </dd>
              </div>
              <div className="flex justify-between gap-4">
                <dt className="text-[#6E7D75]">Signed-in role</dt>
                <dd className="font-medium text-[#28352F]">
                  {principal ? `${principal.display_name} (${formatRoleLabel(principal.role)})` : "—"}
                </dd>
              </div>
              <div className="flex justify-between gap-4">
                <dt className="text-[#6E7D75]">Comparison adapter</dt>
                <dd className="font-mono-data text-[12px] text-[#53625A]">
                  {health?.llm_model ?? "fixture"}
                </dd>
              </div>
              <div className="border-t border-[#E3E5DF] pt-2.5 text-[12px] leading-relaxed text-[#53625A]">
                Access boundaries are enforced by the ChartLock application gateway under a
                single-account deployment. Switching roles signs into a separate server session
                and clears previous-role data.
              </div>
            </dl>

            <div className="mt-5 flex justify-end">
              <button
                type="button"
                onClick={() => setDetailsOpen(false)}
                className="inline-flex min-h-[40px] items-center justify-center rounded-[10px] bg-[#34594D] px-5 py-2 text-[14px] font-semibold text-white transition-colors hover:bg-[#27453B]"
              >
                Done
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Restart Demo Confirmation Dialog */}
      {confirmResetOpen && (
        <div
          className="animate-backdrop fixed inset-0 z-50 flex items-center justify-center bg-[#1F2B25]/40 p-4"
          onClick={() => setConfirmResetOpen(false)}
        >
          <div
            role="alertdialog"
            aria-modal="true"
            aria-labelledby="restart-demo-title"
            aria-describedby="restart-demo-desc"
            onClick={(e) => e.stopPropagation()}
            className="animate-reveal w-full max-w-md rounded-xl border border-[#E3E5DF] bg-white p-6 shadow-[0_20px_48px_-12px_rgba(40,53,47,0.22)]"
          >
            <h2 id="restart-demo-title" className="text-[17px] font-semibold text-[#28352F]">
              Restart Priya’s demo?
            </h2>
            <p id="restart-demo-desc" className="mt-2 text-[14px] leading-relaxed text-[#53625A]">
              This clears the local review decisions and shared update for Priya Sharma so you can
              walk through the case from the beginning.
            </p>
            <div className="mt-6 flex flex-col-reverse gap-2.5 sm:flex-row sm:justify-end">
              <button
                type="button"
                onClick={() => setConfirmResetOpen(false)}
                className="inline-flex min-h-[40px] items-center justify-center rounded-[10px] border border-[#CBD0C6] bg-white px-4 py-2 text-[14px] font-medium text-[#28352F] transition-colors hover:bg-[#F7F7F2]"
              >
                Keep current state
              </button>
              <button
                type="button"
                disabled={resetting}
                onClick={() => {
                  setConfirmResetOpen(false);
                  onResetFixture();
                }}
                className="inline-flex min-h-[40px] items-center justify-center rounded-[10px] bg-[#A63232] px-4 py-2 text-[14px] font-semibold text-white transition-colors hover:bg-[#8A2727] disabled:opacity-60"
              >
                Restart demo
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}
