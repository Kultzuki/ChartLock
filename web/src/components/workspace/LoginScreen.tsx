"use client";

import React, { useState } from "react";
import { KeyRound, ShieldCheck, Stethoscope, Pill, Receipt, Eye, User } from "lucide-react";
import { api } from "@/lib/api";
import type { RuntimeMode } from "@/lib/types";

export interface RoleOption {
  id: "clinical" | "pharmacy" | "billing" | "demo_coordinator";
  label: string;
  username: string;
  person: string;
  scope: string;
  icon: React.ComponentType<{ className?: string }>;
}

const ROLE_OPTIONS: RoleOption[] = [
  {
    id: "clinical",
    label: "Doctor",
    username: "clinician_1",
    person: "Dr. Meera Nair, MD",
    scope: "Compare visit notes and choose what to share with Pharmacy",
    icon: Stethoscope,
  },
  {
    id: "pharmacy",
    label: "Pharmacy",
    username: "pharmacist_1",
    person: "Arjun Patel, PharmD",
    scope: "Check medicines against updates shared by the doctor",
    icon: Pill,
  },
  {
    id: "billing",
    label: "Billing",
    username: "billing_1",
    person: "Kavita Rao, CPC",
    scope: "Check insurance claims and see which forms are missing",
    icon: Receipt,
  },
  {
    id: "demo_coordinator",
    label: "Auditor",
    username: "demo_comparator",
    person: "Demo Comparison Coordinator",
    scope: "Compare what each team can see in the offline demo",
    icon: Eye,
  },
];

interface LoginScreenProps {
  mode?: RuntimeMode;
  onSuccess?: () => void;
}

export function LoginScreen({ mode = "fixture", onSuccess }: LoginScreenProps) {
  const [selectedRole, setSelectedRole] = useState<RoleOption>(ROLE_OPTIONS[0]);
  const [username, setUsername] = useState(ROLE_OPTIONS[0].username);
  const [password, setPassword] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const isConnected = mode !== "fixture";

  const handleSelectRole = (role: RoleOption) => {
    setSelectedRole(role);
    setUsername(role.username);
    setError(null);
  };

  const handleSubmit = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmedUser = username.trim();
    if (!trimmedUser) {
      setError("Please enter a username.");
      return;
    }
    if (isConnected && !password.trim()) {
      setError("Enter your demo password.");
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      await api.logout().catch(() => undefined);
      await api.login(trimmedUser, password.trim() || undefined);
      setPassword("");
      if (onSuccess) {
        onSuccess();
      } else {
        window.location.href = "/";
      }
    } catch {
      setError(
        isConnected
          ? "Sign-in failed. Check your selected role and password."
          : "Sign-in failed. Check that the username matches a synthetic demo account."
      );
      setSubmitting(false);
    }
  };

  return (
    <main className="flex min-h-screen w-full items-center justify-center bg-gradient-to-br from-[#DDF2F1] via-[#E8F6F5] to-[#D4ECEB] p-4 sm:p-6 md:p-10">
      <div className="relative grid w-full max-w-[940px] overflow-hidden rounded-[22px] bg-white shadow-[0_28px_70px_-18px_rgba(13,79,86,0.22)] md:min-h-[560px] md:grid-cols-[46%_54%]">
        {/* Left Curved Teal Hero Panel */}
        <section
          aria-label="ChartLock welcome panel"
          className="relative flex flex-col justify-between overflow-hidden bg-[#28B7B2] px-6 py-5 text-white sm:px-8 md:py-10"
        >
          {/* Subtle diagonal light facet (matches reference visual rhythm) */}
          <div
            aria-hidden="true"
            className="pointer-events-none absolute -top-12 left-10 h-[130%] w-[55%] -skew-x-[22deg] bg-white/10"
          />

          {/* Organic curved right edge on desktop */}
          <svg
            aria-hidden="true"
            viewBox="0 0 100 560"
            preserveAspectRatio="none"
            className="pointer-events-none absolute right-0 top-0 hidden h-full w-16 md:block"
          >
            <path
              d="M100,0 L100,560 L20,560 C82,465 92,355 48,255 C14,175 18,80 62,0 Z"
              fill="#FFFFFF"
            />
          </svg>

          {/* Vertical "Welcome" display wordmark (desktop) */}
          <div
            aria-hidden="true"
            className="pointer-events-none absolute left-4 top-8 hidden select-none text-[42px] font-bold tracking-[0.04em] text-white/65 md:block"
            style={{ writingMode: "vertical-rl" }}
          >
            Welcome
          </div>

          {/* Mobile top brand badge */}
          <div className="relative z-10 flex items-center gap-2 md:pl-12">
            <span className="inline-flex h-8 w-8 items-center justify-center rounded-lg bg-white/20 backdrop-blur-sm">
              <ShieldCheck className="h-4.5 w-4.5 text-white" />
            </span>
            <span className="text-[15px] font-semibold tracking-wide text-white">
              ChartLock
            </span>
            <span className="ml-auto rounded-full bg-white/15 px-2.5 py-0.5 text-[11px] font-medium text-white/90 md:hidden">
              {isConnected ? "Connected" : "Fictional patients"}
            </span>
          </div>

          {/* Clean minimal ChartLock shield & record illustration (hidden on compact mobile so Sign in fits above fold) */}
          <div className="relative z-10 hidden items-center justify-center md:my-0 md:flex md:pl-8 md:pr-10">
            <svg
              viewBox="0 0 240 200"
              className="h-auto w-full max-w-[220px] drop-shadow-[0_16px_28px_rgba(10,82,80,0.22)]"
              role="img"
              aria-label="ChartLock privacy shield"
            >
              {/* Subtle back layer card */}
              <rect
                x="44"
                y="26"
                width="148"
                height="136"
                rx="18"
                fill="#FFFFFF"
                fillOpacity="0.22"
              />
              {/* Main crisp chart card */}
              <rect
                x="32"
                y="38"
                width="148"
                height="136"
                rx="18"
                fill="#FFFFFF"
              />
              {/* Minimal chart header bar */}
              <rect x="52" y="60" width="54" height="8" rx="4" fill="#0D7377" />
              <rect x="52" y="76" width="88" height="6" rx="3" fill="#CFEAE8" />
              <rect x="52" y="92" width="72" height="6" rx="3" fill="#E3F4F3" />
              <rect x="52" y="108" width="96" height="6" rx="3" fill="#E3F4F3" />
              {/* Bounded shared highlight pill */}
              <rect x="52" y="128" width="66" height="22" rx="11" fill="#E8F8F7" />
              <circle cx="65" cy="139" r="4" fill="#28B7B2" />
              <rect x="75" y="136" width="32" height="6" rx="3" fill="#28B7B2" />
              {/* Overlapping lock shield badge */}
              <g transform="translate(138, 102)">
                <path
                  d="M34 4 L62 14 V38 C62 56 49 69 34 76 C19 69 6 56 6 38 V14 Z"
                  fill="#0D7377"
                  stroke="#FFFFFF"
                  strokeWidth="4"
                  strokeLinejoin="round"
                />
                <path
                  d="M23 39 L31 47 L46 31"
                  fill="none"
                  stroke="#FFFFFF"
                  strokeWidth="4.5"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </g>
            </svg>
          </div>

          {/* Bottom tagline */}
          <div className="relative z-10 mt-3 md:mt-0 md:pl-10 md:pr-10">
            <p className="text-[11px] font-semibold uppercase tracking-[0.16em] text-white/90">
              Sign in to ChartLock
            </p>
            <p className="mt-1 text-[12px] text-white/75">
              Choose a team below. We’ll fill in the username for you.
            </p>
          </div>
        </section>

        {/* Right White Login Form Panel */}
        <section className="flex flex-col justify-center bg-white px-6 py-8 sm:px-10 md:px-12 md:py-10">
          <div className="mx-auto w-full max-w-[360px]">
            <h1 className="text-center text-[28px] font-bold tracking-[0.1em] text-[#28B7B2]">
              Sign in
            </h1>

            {/* Role selector for all roles */}
            <div className="mt-6">
              <p className="mb-2 text-[11px] font-semibold uppercase tracking-[0.08em] text-[#64748B]">
                Choose your role
              </p>
              <div
                role="tablist"
                aria-label="Sign-in role"
                className={isConnected ? "grid grid-cols-3 gap-2" : "grid grid-cols-2 gap-2.5"}
              >
                {ROLE_OPTIONS.filter((role) => !isConnected || role.id !== "demo_coordinator").map((role) => {
                  const Icon = role.icon;
                  const active = selectedRole.id === role.id;
                  return (
                    <button
                      key={role.id}
                      type="button"
                      role="tab"
                      aria-selected={active}
                      onClick={() => handleSelectRole(role)}
                      className={`inline-flex items-center justify-center gap-2 whitespace-nowrap rounded-full border px-3.5 py-2 text-[13px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#28B7B2] focus-visible:ring-offset-1 ${
                        active
                          ? "border-[#28B7B2] bg-[#E8F8F7] text-[#0D6E6B]"
                          : "border-[#E2E8F0] bg-white text-[#475569] hover:border-[#99D9D6] hover:text-[#0D6E6B]"
                      }`}
                    >
                      <Icon className="h-4 w-4 shrink-0" />
                      <span>{role.label}</span>
                    </button>
                  );
                })}
              </div>
              <p className="mt-2.5 text-[12px] leading-relaxed text-[#64748B]">
                <span className="font-semibold text-[#1E293B]">{selectedRole.person}</span>
                {" — "}
                {selectedRole.scope}
              </p>
            </div>

            {/* Clean underline-style form matching reference */}
            <form className="mt-7 space-y-6" onSubmit={handleSubmit}>
              <div>
                <label
                  htmlFor="chartlock-username"
                  className="block text-[12px] font-medium text-[#7B9EA0]"
                >
                  Username
                </label>
                <div className="relative mt-1 flex items-center border-b border-[#CBE3E2] pb-2 focus-within:border-[#28B7B2]">
                  <input
                    id="chartlock-username"
                    name="username"
                    type="text"
                    value={username}
                    onChange={(e) => setUsername(e.target.value)}
                    autoComplete="username"
                    required
                    className="w-full bg-transparent pr-8 text-[14px] font-medium text-[#1E293B] placeholder:text-[#94A3B8] focus:outline-none"
                    placeholder="clinician_1"
                  />
                  <User
                    aria-hidden="true"
                    className="pointer-events-none absolute right-0 h-4 w-4 text-[#28B7B2]"
                  />
                </div>
              </div>

              <div>
                <label
                  htmlFor="chartlock-password"
                  className="block text-[12px] font-medium text-[#7B9EA0]"
                >
                  {isConnected ? "Demo password" : "Password (optional in local demo)"}
                </label>
                <div className="relative mt-1 flex items-center border-b border-[#CBE3E2] pb-2 focus-within:border-[#28B7B2]">
                  <input
                    id="chartlock-password"
                    name="password"
                    type="password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    autoComplete="current-password"
                    required={isConnected}
                    className="w-full bg-transparent pr-8 text-[14px] font-medium text-[#1E293B] placeholder:text-[#94A3B8] focus:outline-none"
                    placeholder={isConnected ? "Enter your demo password" : "••••••••"}
                  />
                  <KeyRound
                    aria-hidden="true"
                    className="pointer-events-none absolute right-0 h-4 w-4 text-[#94C9C7]"
                  />
                </div>
              </div>

              {error && (
                <p
                  role="alert"
                  className="rounded-lg border border-[#F0C4C4] bg-[#FDF2F2] px-3 py-2 text-[12px] font-medium text-[#9E1C22]"
                >
                  {error}
                </p>
              )}

              <div className="pt-2">
                <button
                  type="submit"
                  disabled={submitting}
                  className="w-full rounded-full bg-[#28B7B2] px-6 py-3 text-[15px] font-semibold text-white shadow-[0_10px_22px_-8px_rgba(40,183,178,0.65)] transition-colors hover:bg-[#1FA29D] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#0D7377] focus-visible:ring-offset-2 disabled:cursor-not-allowed disabled:opacity-60"
                >
                  {submitting ? "Signing in…" : "Sign in"}
                </button>
              </div>
            </form>
          </div>
        </section>
      </div>
    </main>
  );
}
