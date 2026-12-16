# ChartLock

**A hospital team needs to share one piece of a patient's story. What happens if that piece turns out to be wrong?**

ChartLock is a planned web app for ContextCon Challenge 06. It helps a doctor and a pharmacist compare records, share a reviewed finding and correct the work that depended on it. Billing staff can still do their jobs without opening the medical file.

**Project stage** — System design v1.0 is frozen. The app and tests still need to be built. The examples below describe intended behavior on fictional records. This is a demonstration for human review only.

## Follow Priya through one visit

Priya is a fictional patient. A doctor is reviewing a proposed medicine. An older visit says “No known allergies.” A more recent emergency note says “Rash after penicillin.” The same note mentions an unrelated personal issue. The pharmacist needs enough information to review the order. Sending the full note would also reveal that private detail.

### 1. What does pharmacy know right now?

The pharmacist opens Priya's record. There is a proposed order and no reviewed reaction history available yet. ChartLock says **“History unresolved.”** An empty search cannot tell us that a patient has no allergies.

### 2. What did the clinical assistant find?

The clinical assistant reads the notes it has permission to open. It highlights the two sentences side by side, with dates and links to the originals. The doctor can see the disagreement without searching the whole file.

### 3. What exactly will leave the doctor's workspace?

The doctor sees a preview.

> **Who can read this?** The assigned clinical and pharmacy teams.  
> **What will they see?** A rash after penicillin was reported. The report is unconfirmed.  
> **What stays private?** The complete emergency note and the unrelated details.

The doctor can reject the proposed message. Nothing goes into shared care in that case. Approval gives permission to share that wording. The report can still be medically uncertain.

### 4. How does the pharmacist learn it?

A small background program saves only the approved information in the patient's shared Meko folder. It checks that a fresh pharmacy session can find the right version. The original doctor chat can be closed. The pharmacist can still find the report because the system saved it for authorized readers.

The pharmacy assistant compares that report with the proposed order using a reviewed rule. It asks a person to review a possible conflict and shows the evidence it used. The clinical assistant can include the result in a **handoff**, a short summary for the next person taking care of Priya.

### 5. Can billing see the same thing?

Billing can check whether a claim is pending. If someone in billing asks for the emergency note, ChartLock declines before fetching it and records the denied request. The restriction also applies to downloads, previous conversations and the history screen.

### 6. Someone corrects the note. What changes?

A signed fictional correction says the reaction was the mother's. The clinician reviews it and withdraws the earlier statement about Priya. Pharmacy only needs to learn that the earlier report was entered in error.

| Item | What ChartLock should do |
|---|---|
| Original report | Keep it in the authorized history. Stop using it for new decisions immediately. |
| Pharmacy alert based on that report | Mark it outdated and repeat the check with the corrected information. |
| Summary that quoted the alert | Mark it for revision, even though it never quoted the original note directly. |
| Claim status and a second patient's chart | Leave them alone. Neither relied on the corrected report. |

While the new version is being saved, the app shows **“Update pending.”** If a draft was being written from the old version, it gets checked again before anyone sees it. Removing an earlier reason for concern does not establish that a medicine is safe.

### 7. Can someone explain what happened later?

An authorized reviewer opens **What changed?** They can follow the original note to the approved message, the rule, the alert, the handoff and the correction. They can see what was known at the time and what people should use today. Opening historical evidence is itself subject to permission checks.

## What users see on screen

| Screen | Question it answers |
|---|---|
| Care workspace | What matters for this visit, and what am I being asked to review? |
| Access comparison | Can each team do its job while private material stays out of its view? Only an authorized demonstrator can compare sessions. |
| Decision timeline | Why did this alert appear, who approved the information, and what changed later? |

## What each part does behind the scenes

An **agent** is an AI assistant with a specific job and a limited set of actions. Three assistants can use the same AI model while receiving different information. The people using the app remain responsible for review.

| Part | Job |
|---|---|
| Clinical assistant | Finds disagreements in visit notes, prepares a summary and suggests a small fact to share. |
| Pharmacy assistant | Compares orders with reviewed reports, medication history and relevant lab results. Points out missing information. |
| Billing assistant | Checks a claim or identifies missing administrative details. |
| Next.js website | Shows the three screens and progress updates. It displays a draft only after checks finish. |
| Rust backend | Checks the signed-in person, patient's assignment and purpose of each request. Runs the rules and coordinates each step, including waiting for a human. |
| Publisher | A separate program that sends an approved message, checks delivery and handles interrupted saves without blindly creating duplicates. |
| Meko | Keeps searchable documents, permitted conversations, shared facts, saved reports and records of its operations. |
| PostgreSQL | Keeps exact lab values, dates, permissions, versions and links between evidence and the work that used it. AMP is the preferred place to run this database if available. |
| Python, Synthea and Adaption | Prepare imaginary patients, varied writing styles and test cases before the demonstration. Expected answers are kept separately. |

### Meko words in everyday language

- A **datapack** is a folder with an access list. Each patient gets clinical, pharmacy, billing and shared-care folders.
- A **knowledge base** is the searchable collection of source documents, such as visit notes and reviewed reference material.
- A **conversation** is a saved exchange inside the relevant team's folder. It can contain sensitive information.
- **Memory** stores a short fact for later. **Promotion** makes that fact available to members of the same folder. ChartLock creates an approved copy in shared care so the full clinical note stays in clinical.
- An **artifact** is a saved output such as a handoff. A **trace** records steps that led to an output. ChartLock adds its own records for approvals, database checks and denials that happen before Meko is contacted.
- **Learning** here means a later session can use newly approved information. We can repeat a previously unsuccessful search and see whether it improved. The underlying AI model does not need to be retrained.

## How we'll know it works

We'll give a second fictional patient a similar name and a different history to check for mix-ups. We'll test cases where a lab result is missing, too old, inaccessible or temporarily unavailable. The app should explain the difference wherever the user is allowed to know it. We'll also check that a permitted billing request succeeds.

We'll compare the same tasks with all permitted information, with shared memory switched off and with approved memory available. We'll measure mistakes, unsupported claims, unwanted disclosures, missed corrections, time and AI usage. A test plan alone cannot tell us how well the system performs.

**For contributors** — [Frozen system design](ChartLock-design-review.md) · [Next-agent handoff](AGENTS.md) · [50 proposed test cases](evaluation-cases.jsonl)
