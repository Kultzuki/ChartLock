"use client";

import { useEffect, useRef, useState } from "react";
import { ArrowUp, BookOpen, ChevronDown, FileText, LoaderCircle, MessagesSquare, X } from "lucide-react";
import { api, type Draft } from "@/lib/api";
import type { Role } from "@/lib/types";

const topics = {
  clinical: {
    scope: "Ask about visits, medicines or changes to the record",
    action: "Summarize visits",
    questions: ["What changed since the last visit?", "Explain the reaction history", "Draft a handoff"],
  },
  pharmacy: {
    scope: "Ask about the proposed medicine or the latest check",
    action: "Summarize medication",
    questions: ["Explain the alert", "What is missing?", "Explain the latest decision"],
  },
  billing: {
    scope: "Ask about the claim or missing paperwork",
    action: "Summarize claim",
    questions: ["What paperwork is missing?", "Draft a payer follow-up", "Explain the latest decision"],
  },
};
type Props = {
  role: Exclude<Role, "demo_coordinator">;
  session: string;
  patient: string;
  fixture: boolean;
};

export function Assistant({role, session, patient, fixture}: Props) {
  const {scope, action, questions} = topics[role];
  const [open, setOpen] = useState(true);
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<{question:string; draft:Draft} | null>(null);
  const [error, setError] = useState("");
  const panel = useRef<HTMLElement>(null);
  const pending = useRef<AbortController | null>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => () => pending.current?.abort(), []);

  // A read-only revision check. Never send a second request to the model.
  useEffect(() => {
    if (!answer) return;
    const abort = new AbortController();
    let checking = false;
    async function verify() {
      if (!answer || checking || document.hidden) return;
      checking = true;
      try {
        const r = await api.ask(patient, session, answer.question, abort.signal, answer.draft.revision);
        if (!("current" in r) || !r.current) throw new Error();
      } catch {
        if (!abort.signal.aborted) {
          setAnswer(null);
          setError("The record may have changed. Ask again to check the latest information.");
        }
      } finally { checking = false; }
    }
    const interval = window.setInterval(verify, 15000);
    window.addEventListener("focus", verify);
    return () => {
      abort.abort();
      window.clearInterval(interval);
      window.removeEventListener("focus", verify);
    };
  }, [patient, session, answer]);

  function close() {
    pending.current?.abort();
    setAnswer(null);
    setOpen(false);
    setError("");
    setQuery("");
    setBusy(false);
    toggle.current?.focus();
  }

  async function ask(value:string) {
    // Resolve follow-ups against the last question only. The server rebuilds
    // evidence each time, so a previous answer never becomes a new source.
    const more = /^(tell me more|more details?|explain further|in detail|why)[?.!]*$/i.test(value.trim());
    const question = answer && more ? answer.question.replace(/ in detail$/, "") + " in detail" : value.trim();
    if (!question.trim() || busy) return;
    pending.current?.abort();
    const controller = new AbortController();
    pending.current = controller;
    setOpen(true);
    setBusy(true);
    setAnswer(null);
    setError("");
    try {
      const draft = await api.ask(patient, session, question, controller.signal);
      if (controller.signal.aborted || "current" in draft) return;
      setAnswer({question, draft});
      requestAnimationFrame(() => {
        if (!controller.signal.aborted && (panel.current?.getBoundingClientRect().top ?? 0) < 120) {
          panel.current?.scrollIntoView({block:"start"});
        }
      });
      setQuery("");
    } catch (e) {
      if (!controller.signal.aborted) {
        const status = (e as {status?: number}).status;
        setError(status && [403,409,422,503].includes(status) && e instanceof Error
          ? e.message : "We couldn’t prepare an answer. Try again in a moment.");
      }
    } finally {
      if (!controller.signal.aborted) setBusy(false);
    }
  }

  return (
    <section ref={panel} aria-label="Ask ChartLock" className="scroll-mt-4 lg:scroll-mt-32 overflow-hidden rounded-xl border border-[#CDDDCF] bg-white text-[#28352F]"
      onKeyDown={e => { if (open && e.key === "Escape") close(); }}>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2 bg-[#F2F6F2] px-4 py-3 sm:px-5">
        <button ref={toggle} type="button" aria-expanded={open} aria-controls="assistant-content"
          onClick={() => { if (open) close(); else { setOpen(true); requestAnimationFrame(() => input.current?.focus()); } }}
          className="flex min-h-11 flex-1 items-center gap-3 text-left text-[#34594D] hover:text-[#20382E]">
          <MessagesSquare size={21} aria-hidden className="shrink-0" />
          <span className="min-w-[158px]">
            <span className="flex items-center gap-2 text-[15px] font-bold">Ask ChartLock
              <ChevronDown aria-hidden size={16} className={open ? "rotate-180" : ""} />
            </span>
            <span className="mt-0.5 block text-[13px] text-[#53625A]">{scope}</span>
          </span>
        </button>
        <button type="button" disabled={busy} onClick={() => ask(action)}
          className="inline-flex min-h-11 w-full items-center justify-center gap-2 rounded-[10px] border border-[#B4CABB] bg-white px-4 text-sm font-semibold text-[#34594D] hover:bg-[#E8EFE8] disabled:opacity-60 sm:w-auto">
          <FileText size={16} aria-hidden />{action}
        </button>
      </div>
      <div hidden={!open} id="assistant-content" className="px-4 pb-4 sm:px-5">
        {open && <div className="motion-safe:animate-reveal">
          <div className="flex items-center justify-between gap-3 py-2 text-[13px] text-[#53625A]">
            <span>{fixture ? "Offline demo" : "AI assistant"} · Check this draft before using it. It stays in your workspace.</span>
            <button type="button" aria-label="Close assistant" className="grid size-11 shrink-0 place-items-center rounded-lg hover:bg-[#F2F6F2]" onClick={close}><X size={18} /></button>
          </div>
          <div role="status" aria-live="polite">
            {busy && <p className="flex items-center gap-2 pb-4 text-sm"><LoaderCircle size={18} aria-hidden className="motion-safe:animate-spin" />Checking the records you can see…</p>}
            {error && <p className="pb-4 text-sm text-[#A63232]">{error}</p>}
            {answer && <article className="max-w-[70ch] pb-4">
              <h3 className="mb-3 text-lg font-bold">{answer.draft.title}</h3>
              <ul className="space-y-3">
                {answer.draft.entries.map(({text, source}, i) => (
                  <li key={i} className="break-words text-[15px] leading-relaxed">
                    {text}
                    <details className="mt-1 text-[13px] text-[#34594D]">
                      <summary className="w-fit cursor-pointer rounded-sm font-semibold underline-offset-4 hover:underline">
                        <BookOpen aria-hidden className="mr-1 inline" size={14} /> {source.label}
                      </summary>
                      <div className="mt-2 rounded-lg bg-[#F7F7F2] p-3 text-[#28352F]">
                        <p className="whitespace-pre-wrap text-sm leading-relaxed">{source.excerpt}</p>
                        <p className="mt-2 break-all text-xs text-[#53625A]">{source.reference}</p>
                      </div>
                    </details>
                  </li>
                ))}
              </ul>
              {!answer.question.endsWith(" in detail") &&
                <button type="button" className="min-h-11 text-sm font-semibold text-[#34594D] underline underline-offset-4" onClick={() => ask("Tell me more")}>Show more detail</button>}
            </article>}
          </div>
          {error.includes("outside this workspace") && <button type="button" className="mb-3 min-h-11 text-sm font-semibold text-[#34594D] underline underline-offset-4" onClick={() => ask("Why was access denied?")}>Why was access denied?</button>}
          <form className="flex items-center gap-2 rounded-[10px] border border-[#CBD0C6] p-1.5 focus-within:border-[#34594D]"
            onSubmit={e => { e.preventDefault(); void ask(query); }}>
            <input ref={input} value={query} aria-label="Ask about this record" maxLength={240}
              onChange={e=>setQuery(e.target.value)} placeholder="Ask a question or choose one below"
              className="min-w-0 flex-1 px-2 text-base placeholder:text-[#53625A]" />
            <button type="submit" aria-label="Send question" disabled={busy || !query.trim()}
              className="grid size-11 shrink-0 place-items-center rounded-lg bg-[#34594D] text-white hover:bg-[#27453B] disabled:bg-[#E8EFE8] disabled:text-[#53625A]">
              <ArrowUp size={19} />
            </button>
          </form>
          <div className="mt-2 flex flex-wrap gap-x-5">
            {[...questions, ...(role === "clinical" ? ["What is missing?", "Explain the latest decision"] : [])].map(q =>
              <button type="button" key={q} disabled={busy} onClick={() => ask(q)}
                className="min-h-11 text-left text-sm font-semibold text-[#34594D] underline-offset-4 hover:underline disabled:opacity-60">{q}</button>)}
          </div>
        </div>}
      </div>
    </section>
  );
}
