"use client";

import { useEffect, useRef, useState } from "react";
import {
  FileText,
  GitBranch,
  History,
  Info,
  LayoutGrid,
  MoreHorizontal,
  Pill,
  Receipt,
  RotateCcw,
  ShieldCheck,
  UserCheck,
  Users,
  X,
} from "lucide-react";
import type {
  ActiveScreen,
  AuthenticatedPrincipal,
  HealthStatus,
  PatientProfile,
  Role,
} from "@/lib/types";
import { formatRoleLabel } from "@/lib/format";

interface ChartHeaderProps {
  principal: AuthenticatedPrincipal | null;
  health: HealthStatus | null;
  activeScreen: ActiveScreen;
  patients: PatientProfile[];
  selectedPatientId: string;
  activityCount: number;
  switchingRole: boolean;
  resetting: boolean;
  onSelectScreen: (screen: ActiveScreen) => void;
  onSelectPatient: (patientId: string) => void;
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
  activeScreen,
  patients,
  selectedPatientId,
  activityCount,
  switchingRole,
  resetting,
  onSelectScreen,
  onSelectPatient,
  onSwitchSession,
  onOpenActivity,
  onResetFixture,
}: ChartHeaderProps) {
  const mode = health?.mode ?? "fixture";
  const selectedPatient =
    patients.find((p) => p.patient_id === selectedPatientId) ?? patients[0] ?? null;
  const selectedPatientLabel = selectedPatient?.full_name ?? selectedPatientId;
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
        <div className="mx-auto flex max-w-[1080px] flex-col gap-2.5 px-4 py-2.5 sm:px-6 lg:flex-row lg:items-center lg:justify-between lg:gap-3 lg:px-8 xl:gap-6">
          {/* Row 1 on mobile/tablet: Brand + Utility actions */}
          <div className="flex min-w-0 items-center justify-between gap-3 lg:justify-start">
            <div className="flex min-w-0 items-center gap-3">
              <div className="flex shrink-0 items-center gap-2">
                <span
                  className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-[#34594D] text-white"
                  aria-hidden="true"
                >
                  <ShieldCheck className="h-4 w-4" strokeWidth={1.85} />
                </span>
                <span className="whitespace-nowrap text-[15px] font-semibold tracking-[-0.015em] text-[#28352F]">
                  ChartLock
                </span>
              </div>

              {principal && (
                <>
                  <span className="hidden h-4 w-px shrink-0 bg-[#E3E5DF] sm:inline-block" aria-hidden="true" />
                  <div className="hidden min-w-0 items-center gap-2 sm:flex">
                    <span className="max-w-[155px] truncate text-[13px] font-medium text-[#53625A] xl:max-w-[230px]">
                      {principal.display_name}
                    </span>
                    <span className="shrink-0 whitespace-nowrap rounded-md bg-[#F1F2EC] px-2 py-0.5 text-[11px] font-medium text-[#53625A]">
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
          <div className="flex shrink-0 items-center gap-2">
            {mode === "fixture" && (
              <div className="flex w-full items-center gap-2 lg:w-auto">
                <span className="hidden shrink-0 whitespace-nowrap text-[12px] font-medium text-[#6E7D75] xl:inline">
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
                        className={`inline-flex min-h-[34px] shrink-0 whitespace-nowrap items-center justify-center gap-1.5 rounded-[8px] px-2.5 py-1 text-[12px] font-medium transition-colors duration-150 sm:px-3 sm:text-[13px] ${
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
              className="hidden min-h-[36px] shrink-0 whitespace-nowrap items-center gap-1.5 rounded-[10px] border border-[#E3E5DF] bg-white px-3 py-1.5 text-[13px] font-medium text-[#28352F] transition-colors duration-150 hover:bg-[#F7F7F2] lg:inline-flex"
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

                  {mode === "fixture" && (
                    <button
                      type="button"
                      role="menuitem"
                      disabled={switchingRole}
                      onClick={() => {
                        setMenuOpen(false);
                        onSwitchSession(
                          principal?.username === "clinician_p101_only"
                            ? "clinician_1"
                            : "clinician_p101_only"
                        );
                      }}
                      className="flex min-h-[38px] w-full items-center gap-2.5 rounded-lg px-3 py-2 text-left text-[13px] font-medium text-[#28352F] transition-colors hover:bg-[#F7F7F2] disabled:opacity-50"
                    >
                      <UserCheck className="h-4 w-4 text-[#34594D]" strokeWidth={1.75} />
                      {principal?.username === "clinician_p101_only"
                        ? "Switch to Dr. Meera Nair (P-101 & P-102)"
                        : "Test P-101-only doctor (G09)"}
                    </button>
                  )}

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

        {/* Cohesive 3-Screen Navigation + Authorized Patient Switcher */}
        <div className="border-t border-[#EFEFE9] bg-[#F7F7F2]/90">
          <div className="mx-auto flex max-w-[1080px] flex-col gap-2 px-4 py-2 sm:px-6 md:flex-row md:items-center md:justify-between lg:px-8">
            <nav
              aria-label="Primary sections"
              className="flex flex-wrap items-center gap-1"
            >
              {(
                [
                  { id: "workspace", label: "Care workspace", icon: LayoutGrid },
                  { id: "comparison", label: "Access comparison", icon: Users },
                  { id: "timeline", label: "Decision timeline", icon: GitBranch },
                ] as const
              ).map((tab) => {
                const TabIcon = tab.icon;
                const active = activeScreen === tab.id;
                return (
                  <button
                    key={tab.id}
                    type="button"
                    disabled={switchingRole}
                    aria-current={active ? "page" : undefined}
                    onClick={() => onSelectScreen(tab.id)}
                    className={`inline-flex min-h-[36px] shrink-0 whitespace-nowrap items-center justify-center gap-1.5 rounded-[9px] px-2.5 py-1.5 text-[12px] font-semibold transition-colors sm:px-3 sm:text-[13px] ${
                      active
                        ? "bg-white text-[#34594D] shadow-[0_1px_2px_rgba(40,53,47,0.06)] ring-1 ring-[#CDDDCF]"
                        : "text-[#53625A] hover:bg-white/70 hover:text-[#28352F]"
                    } disabled:opacity-60`}
                  >
                    <TabIcon className="hidden h-3.5 w-3.5 shrink-0 sm:inline" strokeWidth={1.85} />
                    <span>{tab.label}</span>
                  </button>
                );
              })}
            </nav>

            {patients.length > 0 && (
              <nav
                aria-label="Select synthetic patient"
                className="flex flex-wrap items-center gap-1.5"
              >
                <span className="hidden text-[12px] font-medium text-[#6E7D75] lg:inline">
                  Patient
                </span>
                {patients.map((p) => {
                  const active = p.patient_id === selectedPatientId;
                  return (
                    <button
                      key={p.patient_id}
                      type="button"
                      disabled={switchingRole}
                      aria-pressed={active}
                      onClick={() => onSelectPatient(p.patient_id)}
                      className={`inline-flex min-h-[34px] items-center gap-1.5 rounded-[9px] px-2.5 py-1 text-[12px] font-medium transition-colors ${
                        active
                          ? "bg-[#34594D] text-white shadow-[0_1px_2px_rgba(40,53,47,0.12)]"
                          : "border border-[#E3E5DF] bg-white text-[#28352F] hover:border-[#34594D] hover:text-[#34594D]"
                      } disabled:opacity-60`}
                    >
                      <span className="font-semibold">{p.full_name}</span>
                      <span
                        className={`rounded px-1.5 py-0.5 font-mono-data text-[10px] font-semibold ${
                          active
                            ? "bg-white/20 text-white"
                            : "bg-[#F1F2EC] text-[#53625A]"
                        }`}
                      >
                        {p.patient_id}
                      </span>
                    </button>
                  );
                })}
              </nav>
            )}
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
              {health?.quota && (
                <div className="flex justify-between gap-4">
                  <dt className="text-[#6E7D75]">Recorded usage</dt>
                  <dd className="font-mono-data text-[11px] text-[#53625A]">
                    Meko {health.quota.meko_calls_total} · Nebius {health.quota.nebius_calls_total}{" "}
                    · Gemini {health.quota.gemini_calls_total}
                  </dd>
                </div>
              )}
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
              Restart {selectedPatientLabel}’s demo?
            </h2>
            <p id="restart-demo-desc" className="mt-2 text-[14px] leading-relaxed text-[#53625A]">
              This clears the local review decisions and shared update for {selectedPatientLabel} (
              {selectedPatientId}) so you can walk through the case from the beginning. Other
              patients stay untouched.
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
