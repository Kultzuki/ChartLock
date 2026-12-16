"use client";

import { useEffect, useRef } from "react";
import { ChevronDown, FileText, Lock, X } from "lucide-react";
import type { ClinicalDocument } from "@/lib/types";
import { formatReadableDate, formatVisitKind } from "@/lib/format";

interface SourceNoteDrawerProps {
  document: ClinicalDocument | null;
  highlightQuotes: string[];
  onClose: () => void;
}

function renderNoteLine(
  line: string,
  idx: number,
  quotes: string[],
  markRef: React.RefObject<HTMLElement | null>
) {
  const isPrivate = line.startsWith("Social history note");
  if (isPrivate) {
    return (
      <div
        key={idx}
        className="my-4 rounded-xl border border-[#CDDDCF] bg-[#F2F6F2] p-4 text-[14px] text-[#46564E]"
      >
        <div className="mb-1.5 flex items-center gap-1.5 font-sans text-[12px] font-semibold text-[#28352F]">
          <Lock className="h-3.5 w-3.5 shrink-0 text-[#34594D]" strokeWidth={1.8} />
          Private clinical detail · Never shared with Pharmacy or Billing
        </div>
        <p className="font-clinical text-[15px] leading-[1.7] text-[#324039]">{line}</p>
      </div>
    );
  }

  for (const q of quotes) {
    if (!q) continue;
    const pos = line.indexOf(q);
    if (pos !== -1) {
      const before = line.slice(0, pos);
      const after = line.slice(pos + q.length);
      return (
        <p key={idx} className="my-2 font-clinical text-[16px] leading-[1.75] text-[#28352F]">
          {before}
          <mark
            ref={markRef}
            className="rounded-md bg-[#F9ECCB] px-1.5 py-0.5 text-[#28352F] ring-1 ring-[#ECD49E]"
          >
            {q}
          </mark>
          {after}
        </p>
      );
    }
  }

  return (
    <p key={idx} className="my-2 font-clinical text-[16px] leading-[1.75] text-[#28352F]">
      {line}
    </p>
  );
}

export function SourceNoteDrawer({
  document: doc,
  highlightQuotes,
  onClose,
}: SourceNoteDrawerProps) {
  const closeBtnRef = useRef<HTMLButtonElement>(null);
  const markRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (!doc) return;
    closeBtnRef.current?.focus();

    const scrollTimer = window.setTimeout(() => {
      markRef.current?.scrollIntoView({ block: "center", behavior: "auto" });
    }, 60);

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.clearTimeout(scrollTimer);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [doc, onClose]);

  if (!doc) return null;

  const lines = doc.content
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0);

  return (
    <div
      className="animate-backdrop fixed inset-0 z-50 flex justify-end bg-[#1F2B25]/40 lg:top-[57px] lg:z-30"
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="source-note-title"
        onClick={(e) => e.stopPropagation()}
        className="animate-drawer flex h-full w-full flex-col border-l border-[#E3E5DF] bg-white shadow-[0_24px_60px_-12px_rgba(40,53,47,0.24)] sm:max-w-[580px]"
      >
        {/* Header */}
        <div className="flex items-start justify-between gap-4 border-b border-[#E3E5DF] bg-[#F7F7F2] px-5 py-4 sm:px-6">
          <div className="min-w-0">
            <div className="flex items-center gap-2 text-[13px] font-medium text-[#34594D]">
              <FileText className="h-4 w-4 shrink-0" strokeWidth={1.75} />
              <span>
                {formatReadableDate(doc.observed_on)} · {formatVisitKind(doc)}
              </span>
            </div>
            <h2
              id="source-note-title"
              className="mt-1 text-[17px] font-semibold tracking-[-0.015em] text-[#28352F]"
            >
              {doc.title}
            </h2>
          </div>

          <button
            ref={closeBtnRef}
            type="button"
            onClick={onClose}
            aria-label="Close original note"
            className="inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-[10px] border border-[#E3E5DF] bg-white text-[#53625A] transition-colors hover:bg-[#F1F2EC] hover:text-[#28352F]"
          >
            <X className="h-4 w-4" strokeWidth={1.8} />
          </button>
        </div>

        {/* Verbatim Clinical Text */}
        <div className="flex-1 overflow-y-auto px-5 py-6 sm:px-7">
          <div className="mx-auto max-w-[62ch]">
            {lines.map((line, idx) => renderNoteLine(line, idx, highlightQuotes, markRef))}
          </div>

          <details className="mt-8 rounded-[10px] border border-[#E3E5DF] bg-[#F7F7F2] p-4 text-[13px] text-[#53625A]">
            <summary className="flex cursor-pointer list-none items-center justify-between font-semibold text-[#28352F]">
              <span>Source &amp; integrity details</span>
              <ChevronDown className="h-4 w-4 text-[#6E7D75]" strokeWidth={1.75} />
            </summary>
            <dl className="mt-3 grid grid-cols-[110px_1fr] gap-y-2 border-t border-[#E3E5DF] pt-3 text-[12px]">
              <dt className="text-[#6E7D75]">Document ID</dt>
              <dd className="font-mono-data text-[#28352F]">{doc.document_id}</dd>
              <dt className="text-[#6E7D75]">Version</dt>
              <dd className="font-mono-data text-[#28352F]">v{doc.version}</dd>
              <dt className="text-[#6E7D75]">Observed</dt>
              <dd className="font-mono-data text-[#28352F]">{doc.observed_on}</dd>
              <dt className="text-[#6E7D75]">SHA-256</dt>
              <dd className="break-all font-mono-data text-[#53625A]">{doc.content_sha256}</dd>
            </dl>
          </details>
        </div>

        {/* Footer */}
        <div className="border-t border-[#E3E5DF] bg-white px-5 py-3.5 pb-[max(0.875rem,env(safe-area-inset-bottom))] sm:px-6">
          <button
            type="button"
            onClick={onClose}
            className="inline-flex min-h-[42px] w-full items-center justify-center rounded-[10px] bg-[#34594D] px-5 py-2 text-[14px] font-semibold text-white transition-colors hover:bg-[#27453B] sm:w-auto"
          >
            Back to case
          </button>
        </div>
      </div>
    </div>
  );
}
