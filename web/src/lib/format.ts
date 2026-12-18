import type { AuditEventView, ClinicalDocument, Role } from "./types";

const MONTHS = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
];

/**
 * Formats an ISO date string (YYYY-MM-DD or full ISO timestamp) into an everyday readable date,
 * e.g. "2026-04-12" -> "12 Apr 2026".
 */
export function formatReadableDate(input: string): string {
  const datePart = input.slice(0, 10);
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(datePart);
  if (!match) return input;
  const year = match[1];
  const monthIdx = Number(match[2]) - 1;
  const day = Number(match[3]);
  if (monthIdx < 0 || monthIdx > 11 || Number.isNaN(day)) return input;
  return `${day} ${MONTHS[monthIdx]} ${year}`;
}

export function formatReadableTime(iso: string): string {
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return "";
  return parsed.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
}

export function formatVisitKind(doc: ClinicalDocument): string {
  const lower = `${doc.title} ${doc.doc_type}`.toLowerCase();
  if (lower.includes("addendum") || lower.includes("correction")) {
    return "Signed correction";
  }
  if (lower.includes("primary care") || lower.includes("pcp") || lower.includes("outpatient")) {
    return "Clinic visit";
  }
  if (lower.includes("emergency") || lower.includes("er")) {
    return "Emergency visit";
  }
  return doc.title;
}

export function extractKeyVisitPassage(doc: ClinicalDocument): string | null {
  const lines = doc.content.split("\n").map((l) => l.trim());
  const correctionLine = lines.find((line) => line.startsWith("Correction Statement:"));
  if (correctionLine) {
    return correctionLine.replace(/^Correction Statement:\s*/, "");
  }
  const allergyLine = lines.find((line) => line.startsWith("Allergies reviewed:"));
  if (allergyLine) return allergyLine;
  const medReaction = lines.find((line) => line.startsWith("Medication & Reaction History:"));
  if (medReaction) {
    return medReaction.replace(/^Medication & Reaction History:\s*/, "");
  }
  return null;
}

export function formatClaimStatus(status: string): string {
  const normalized = status.replaceAll("_", " ").toLowerCase();
  return normalized.charAt(0).toUpperCase() + normalized.slice(1);
}

export function formatAdminField(field: string): string {
  const known: Record<string, string> = {
    PRIOR_AUTH_REFERENCE_NUMBER: "Insurer’s prior approval number",
  };
  if (known[field]) return known[field];
  const normalized = field.replaceAll("_", " ").toLowerCase();
  return normalized.charAt(0).toUpperCase() + normalized.slice(1);
}

export function formatRoleLabel(role: Role): string {
  if (role === "clinical") return "Doctor";
  if (role === "pharmacy") return "Pharmacy";
  if (role === "demo_coordinator") return "Demo comparison";
  return "Billing";
}

export interface PlainActivityEntry {
  title: string;
  outcomeLabel: string;
  outcomeExplanation: string;
  plainExplanation: string;
  tone: "emerald" | "amber" | "crimson" | "neutral";
  actorLabel: string;
  actorWithRole: string;
  isProviderTrace: boolean;
}

export function describeAuditEvent(ev: AuditEventView): PlainActivityEntry {
  const actorMap: Record<string, { short: string; withRole: string }> = {
    clinician_1: { short: "Dr. Meera Nair", withRole: "Dr. Meera Nair (Doctor)" },
    clinician_p101_only: {
      short: "Dr. Rohan Deshmukh",
      withRole: "Dr. Rohan Deshmukh (Doctor · P-101 only)",
    },
    pharmacist_1: { short: "Arjun Patel", withRole: "Arjun Patel (Pharmacist)" },
    billing_1: { short: "Kavita Rao", withRole: "Kavita Rao (Billing staff)" },
    demo_comparator: {
      short: "Demo Coordinator",
      withRole: "Demo reviewer",
    },
    chartlock_publisher: {
      short: "Sharing worker",
      withRole: "ChartLock delivery service",
    },
  };
  const actor = actorMap[ev.actor_principal_id] ?? {
    short: ev.actor_principal_id,
    withRole: ev.actor_principal_id,
  };

  const actionMeta: Record<string, { title: string; explanation: string }> = {
    assistant_request: {
      title: "Checked access for a question",
      explanation: ev.result === "denied" ? "This question was blocked before any records were opened." : "The question fits the records this team can use.",
    },
    assistant_freshness: {
      title: "Checked for changes to the record",
      explanation: "ChartLock checks whether a draft still matches its sources.",
    },
    assistant_compose: {
      title: ev.result === "allowed" ? "Prepared a private draft" : "Withheld a draft",
      explanation: ev.result === "allowed" ? "Only the person who asked can see this answer." : "ChartLock could not verify an answer. No draft was shown.",
    },
    load_clinical_workspace: {
      title: `Opened clinical chart (${ev.patient_id})`,
      explanation:
        "ChartLock checked that the doctor is on this patient’s care team before showing the notes.",
    },
    load_pharmacy_workspace: {
      title: `Opened Pharmacy view (${ev.patient_id})`,
      explanation:
        "Pharmacy opened the proposed medicine and any warnings the doctor shared.",
    },
    run_clinical_extraction: {
      title: "Started comparing the two visit notes",
      explanation:
        "The doctor asked ChartLock to compare the two visit notes.",
    },
    extract_discrepancy: {
      title:
        ev.result === "no_patient_assertion"
          ? "The report concerns a family member"
          : "Found a reaction difference between visits",
      explanation:
        ev.result === "no_patient_assertion"
          ? "Only a family member had the reported reaction. ChartLock did not create a warning for the patient."
          : "ChartLock found the relevant lines in both notes for the doctor to check.",
    },
    submit_disclosure_decision: {
      title: "Recorded the doctor’s sharing decision",
      explanation:
        "The doctor’s choice was checked against the exact version of this patient’s notes before saving.",
    },
    disclosure_approved: {
      title: "Approved sharing a short warning with Pharmacy",
      explanation:
        "The doctor chose to share a short summary. The full notes stay private.",
    },
    disclosure_rejected: {
      title: "Chose not to share with Pharmacy",
      explanation:
        "The doctor declined to share this update, so nothing was sent to Pharmacy and all notes stayed private.",
    },
    publication_attempt: {
      title: "Checked delivery of the shared warning",
      explanation:
        "ChartLock checked whether Pharmacy received the approved summary.",
    },
    publish_and_verify_shared_fact: {
      title: "Confirmed Pharmacy can see the shared warning",
      explanation:
        "Pharmacy can now check the summary. The full notes remain private.",
    },
    prepare_clinical_handoff: {
      title: "Saved a clinical handoff note",
      explanation:
        "The doctor saved a note for the next care team that links to Pharmacy’s alert.",
    },
    prepare_revised_clinical_handoff: {
      title: "Saved a revised clinical handoff note",
      explanation:
        "The doctor saved a new note after Pharmacy checked the corrected record.",
    },
    load_signed_addendum: {
      title: "Added a signed correction",
      explanation:
        "The correction says a family member had the reaction. Only the clinical team can see those details.",
    },
    propose_correction_withdrawal: {
      title: "Prepared a correction for review",
      explanation:
        "The doctor can now review the request to remove the earlier report.",
    },
    correction_withdrawal_approved: {
      title: "Approved withdrawing the earlier report",
      explanation:
        "ChartLock blocked the earlier report and marked decisions that used it as out of date. The correction is waiting to be sent.",
    },
    correction_withdrawal_rejected: {
      title: "Kept the earlier report",
      explanation:
        "The original report and the decisions based on it are still in place.",
    },
    stale_draft_cancelled: {
      title: "Stopped an outdated check",
      explanation:
        "The record changed before the check finished. The old result was discarded.",
    },
    replay_historical_decision: {
      title: "Reviewed a past decision",
      explanation:
        "ChartLock checked the saved decision without asking AI to run again.",
    },
    download_clinical_artifact: {
      title:
        ev.result === "denied"
          ? "Blocked a handoff download"
          : "Downloaded a verified handoff file",
      explanation:
        ev.result === "denied"
          ? "ChartLock blocked an unauthorized request for a clinical artifact before touching clinical storage."
          : "ChartLock checked the file for changes before sending it to the assigned doctor.",
    },
    delegated_clinical_record_request: {
      title:
        ev.result === "denied"
          ? "Blocked a request to open a patient record"
          : "Allowed a request to open a patient record",
      explanation:
        ev.result === "denied"
          ? "The person who asked could not see this record. ChartLock blocked the request before opening it."
          : "ChartLock checked that the person who requested the record is on the patient’s care team.",
    },
    read_decision_timeline: {
      title: "Opened Decisions",
      explanation:
        "ChartLock showed only the decisions and checks this role can see.",
    },
    privileged_access_comparison: {
      title: "Compared what each team can see",
      explanation:
        "ChartLock checked access separately for each team without changing the records.",
    },
    pharmacy_reconcile: {
      title: "Checked shared warnings for the proposed medicine",
      explanation:
        "The pharmacist started a fresh check to see if the doctor shared any reaction warnings for the proposed medication.",
    },
    reconcile_order: {
      title: "Completed the medicine check",
      explanation:
        ev.result === "review_required"
          ? "The proposed medicine matched the doctor’s shared penicillin-rash warning, so human review is required."
          : "No shared warning was found. The patient’s reaction history is still unclear.",
    },
    request_clinical_source: {
      title: "Blocked Pharmacy from opening private visit notes",
      explanation:
        "Pharmacy tried to view the full hospital note, and ChartLock blocked it before any private text was read.",
    },
    request_clinical_source_note: {
      title: "Blocked Pharmacy from opening private visit notes",
      explanation:
        "Pharmacy tried to view the full hospital note, and ChartLock blocked it before any private text was read.",
    },
    read_claim_status: {
      title: `Checked insurance claim status (${ev.patient_id})`,
      explanation:
        "Billing checked the insurance claim and missing paperwork. No medical notes were opened.",
    },
    request_clinical_er_note: {
      title: "Blocked Billing from opening medical notes",
      explanation:
        "Billing tried to view the emergency room note, and ChartLock blocked the request immediately before touching any medical record.",
    },
    subscribe_progress: {
      title: "Connected for live sharing updates",
      explanation:
        "ChartLock will show the doctor when Pharmacy receives the update.",
    },
    deliver: {
      title: "Delivered approved update to Pharmacy",
      explanation:
        "The system confirmed Pharmacy’s permission and delivered only the approved summary.",
    },
  };

  const resultMeta: Record<
    string,
    { label: string; explanation: string; tone: "emerald" | "amber" | "crimson" | "neutral" }
  > = {
    allowed: {
      label: "Allowed",
      explanation: "Permitted under this role’s privacy rules.",
      tone: "emerald",
    },
    published_verified: {
      label: "Delivered",
      explanation: "Confirmed visible to Pharmacy.",
      tone: "emerald",
    },
    approved: {
      label: "Approved",
      explanation: "Doctor approved sharing this summary.",
      tone: "emerald",
    },
    pending_review: {
      label: "Needs doctor’s review",
      explanation: "Waiting for the doctor to approve or decline sharing.",
      tone: "amber",
    },
    review_required: {
      label: "Review required",
      explanation: "A doctor and pharmacist need to review this medicine before proceeding.",
      tone: "amber",
    },
    history_unresolved: {
      label: "No warnings yet",
      explanation: "No shared warnings exist yet; this does not confirm the medicine is safe.",
      tone: "amber",
    },
    ambiguous_reconciling: {
      label: "Checking delivery",
      explanation: "Still confirming whether Pharmacy received the update.",
      tone: "amber",
    },
    intent: {
      label: "In progress",
      explanation: "Background sharing step started.",
      tone: "neutral",
    },
    denied: {
      label: "Blocked",
      explanation: "Stopped automatically by ChartLock’s privacy rules.",
      tone: "crimson",
    },
    rejected: {
      label: "Not shared",
      explanation: "Doctor chose to keep this update private.",
      tone: "crimson",
    },
    verification_failed: {
      label: "Delivery paused",
      explanation: "Could not confirm delivery, so sharing paused for manual review.",
      tone: "crimson",
    },
    verification_pending: {
      label: "Update pending",
      explanation: "The earlier report is blocked while the withdrawal finishes verifying.",
      tone: "amber",
    },
    loaded: {
      label: "Loaded",
      explanation: "Record added to the clinical chart for review.",
      tone: "neutral",
    },
    handoff_prepared: {
      label: "Saved",
      explanation: "The handoff note was saved and checked.",
      tone: "emerald",
    },
    cancelled_stale: {
      label: "Stopped because the record changed",
      explanation: "Blocked from saving because newer evidence arrived.",
      tone: "amber",
    },
    no_patient_assertion: {
      label: "Family history only",
      explanation: "No personal reaction was found. Nothing was sent for sharing.",
      tone: "neutral",
    },
  };

  const actionInfo = actionMeta[ev.action] ?? {
    title: ev.action.replaceAll("_", " ").replace(/^\w/, (c) => c.toUpperCase()),
    explanation: ev.sanitized_summary,
  };

  const mapped = resultMeta[ev.result] ?? {
    label: ev.result.replaceAll("_", " "),
    explanation: ev.sanitized_summary,
    tone: "neutral" as const,
  };

  const isProviderTrace = Boolean(
    ev.meko_conversation_id && !ev.meko_conversation_id.startsWith("fixture-")
  );

  return {
    title: actionInfo.title,
    outcomeLabel: mapped.label,
    outcomeExplanation: mapped.explanation,
    plainExplanation: actionInfo.explanation,
    tone: mapped.tone,
    actorLabel: actor.short,
    actorWithRole: actor.withRole,
    isProviderTrace,
  };
}
