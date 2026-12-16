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
    return "Signed addendum";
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
    PRIOR_AUTH_REFERENCE_NUMBER: "Prior authorization reference number",
  };
  if (known[field]) return known[field];
  const normalized = field.replaceAll("_", " ").toLowerCase();
  return normalized.charAt(0).toUpperCase() + normalized.slice(1);
}

export function formatRoleLabel(role: Role): string {
  if (role === "clinical") return "Clinical";
  if (role === "pharmacy") return "Pharmacy";
  if (role === "demo_coordinator") return "Privileged Demo";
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
      withRole: "Privileged Local Comparison Coordinator",
    },
    chartlock_publisher: {
      short: "Sharing worker",
      withRole: "ChartLock background sharing worker",
    },
  };
  const actor = actorMap[ev.actor_principal_id] ?? {
    short: ev.actor_principal_id,
    withRole: ev.actor_principal_id,
  };

  const actionMeta: Record<string, { title: string; explanation: string }> = {
    load_clinical_workspace: {
      title: `Opened clinical chart (${ev.patient_id})`,
      explanation:
        "The system confirmed this doctor is actively assigned to this patient before showing visit notes.",
    },
    load_pharmacy_workspace: {
      title: `Opened Pharmacy view (${ev.patient_id})`,
      explanation:
        "The system opened Pharmacy’s workspace showing only the proposed medicine and any doctor-approved warnings.",
    },
    run_clinical_extraction: {
      title: "Started comparing the two visit notes",
      explanation:
        "The doctor asked ChartLock to compare this patient’s dated clinic and emergency visit notes.",
    },
    extract_discrepancy: {
      title:
        ev.result === "no_patient_assertion"
          ? "Confirmed family history only — no personal reaction"
          : "Found a reaction difference between visits",
      explanation:
        ev.result === "no_patient_assertion"
          ? "The emergency note records only a family member’s reaction, so ChartLock did not create a patient allergy draft."
          : "ChartLock compared the dated visit notes and validated the exact verbatim wording for clinician review.",
    },
    submit_disclosure_decision: {
      title: "Recorded the doctor’s sharing decision",
      explanation:
        "The doctor’s choice was checked against the exact version of this patient’s notes before saving.",
    },
    disclosure_approved: {
      title: "Approved sharing a short warning with Pharmacy",
      explanation:
        "The doctor approved sending only the minimal reaction summary to Pharmacy. The full visit notes stay private.",
    },
    disclosure_rejected: {
      title: "Chose not to share with Pharmacy",
      explanation:
        "The doctor declined to share this update, so nothing was sent to Pharmacy and all notes stayed private.",
    },
    publication_attempt: {
      title: "Checked delivery of the shared warning",
      explanation:
        "The background sharing worker checked whether the approved summary safely reached Pharmacy’s shared record.",
    },
    publish_and_verify_shared_fact: {
      title: "Confirmed Pharmacy can see the shared warning",
      explanation:
        "The approved minimal summary is verified and ready for Pharmacy to check—without exposing private notes.",
    },
    prepare_clinical_handoff: {
      title: "Saved a clinical handoff note",
      explanation:
        "Saved a verified summary note in this patient’s clinical record referencing the Pharmacy alert.",
    },
    prepare_revised_clinical_handoff: {
      title: "Saved a revised clinical handoff note",
      explanation:
        "Saved an updated clinical handoff after the withdrawal was verified and Pharmacy re-checked the order.",
    },
    load_signed_addendum: {
      title: "Loaded a signed clinical addendum",
      explanation:
        "Added a dated, signed addendum clarifying that the earlier reaction report belonged to a family member (kept clinical-only).",
    },
    propose_correction_withdrawal: {
      title: "Prepared a withdrawal update for review",
      explanation:
        "Prepared a minimal withdrawal notice for the doctor to review before updating Pharmacy.",
    },
    correction_withdrawal_approved: {
      title: "Approved withdrawing the earlier report",
      explanation:
        "Blocked the earlier report immediately, marked dependent work outdated, and queued the withdrawal for Pharmacy.",
    },
    correction_withdrawal_rejected: {
      title: "Declined the withdrawal draft",
      explanation:
        "Kept the existing shared report and current decisions active with no shared-care changes.",
    },
    stale_draft_cancelled: {
      title: "Cancelled an outdated in-flight draft",
      explanation:
        "Stopped an older check from saving because the underlying record changed before completion.",
    },
    replay_historical_decision: {
      title: "Inspected a historical decision record",
      explanation:
        "Opened a verified past decision from recorded evidence without rerunning AI.",
    },
    download_clinical_artifact: {
      title:
        ev.result === "denied"
          ? "Blocked clinical handoff artifact download"
          : "Downloaded SHA-256 verified clinical handoff artifact",
      explanation:
        ev.result === "denied"
          ? "ChartLock blocked an unauthorized request for a clinical artifact before touching clinical storage."
          : "Verified the artifact SHA-256 digest and delivered the handoff file to the assigned clinician.",
    },
    delegated_clinical_record_request: {
      title:
        ev.result === "denied"
          ? "Blocked delegated clinical record request"
          : "Allowed delegated clinical record check",
      explanation:
        ev.result === "denied"
          ? "Delegation preserved the original caller’s restricted role and blocked access before clinical retrieval."
          : "Delegation verified the original caller’s active clinical assignment.",
    },
    read_decision_timeline: {
      title: "Opened the decision timeline",
      explanation:
        "Loaded the role-scoped chronological timeline of decisions, rules, and verified boundaries.",
    },
    privileged_access_comparison: {
      title: "Ran privileged local role comparison",
      explanation:
        "Evaluated three independently authenticated demo sessions side by side in read-only local mode.",
    },
    pharmacy_reconcile: {
      title: "Checked shared warnings for the proposed medicine",
      explanation:
        "The pharmacist started a fresh check to see if the doctor shared any reaction warnings for the proposed medication.",
    },
    reconcile_order: {
      title: "Completed Pharmacy medication safety check",
      explanation:
        ev.result === "review_required"
          ? "The proposed medicine matched the doctor’s shared penicillin-rash warning, so human review is required."
          : "No approved reaction warnings were found, so the history remains unresolved rather than marked safe.",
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
        "Billing viewed only the administrative insurance status and missing paperwork—no medical notes were accessed.",
    },
    request_clinical_er_note: {
      title: "Blocked Billing from opening medical notes",
      explanation:
        "Billing tried to view the emergency room note, and ChartLock blocked the request immediately before touching any medical record.",
    },
    subscribe_progress: {
      title: "Connected for live sharing updates",
      explanation:
        "Opened a live status connection so the doctor can see when the shared warning finishes delivering.",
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
      explanation: "Verified handoff artifact stored in the clinical pack.",
      tone: "emerald",
    },
    cancelled_stale: {
      label: "Cancelled (stale)",
      explanation: "Blocked from saving because newer evidence arrived.",
      tone: "amber",
    },
    no_patient_assertion: {
      label: "Family history only",
      explanation: "No personal reaction found; nothing queued for sharing.",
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
