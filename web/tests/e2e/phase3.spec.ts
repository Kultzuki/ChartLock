import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { expect, test, type Page } from "@playwright/test";

const SHOTS_DIR = path.resolve(
  __dirname,
  process.env.CHARTLOCK_SHOTS_DIR
    ? path.join(process.env.CHARTLOCK_SHOTS_DIR, "regressions")
    : "../../../docs/phase-4-repair/regressions"
);
const PRIVATE_MARKER_P101 = "PRIVATE-SYNTH-P101-MARKER-7429";
const PRIVATE_MARKER_P102 = "PRIVATE-SYNTH-P102-MARKER-9183";

async function assertNoHorizontalOverflow(page: Page, label: string) {
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth
  );
  expect(overflow, `Horizontal overflow detected at ${label}`).toBe(false);
}

async function restartCurrentPatientDemo(page: Page) {
  await page
    .getByRole("button", { name: "Demo options" })
    .filter({ visible: true })
    .first()
    .click();
  await page.getByRole("menuitem", { name: /Restart demo/i }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Restart demo" }).click();
  await expect(page.getByText("Two visit notes are ready to compare")).toBeVisible({
    timeout: 10_000,
  });
}

function runWorker(): number | null {
  return spawnSync(path.resolve(__dirname, "../../../target/debug/chartlock-publisher"), ["--once"], {
    env: { ...process.env },
    timeout: 8000,
  }).status;
}

async function fullPageShot(page: Page, filename: string) {
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForTimeout(80);
  await page.screenshot({ path: path.join(SHOTS_DIR, filename), fullPage: true });
}

test("Phase 3: P-102 similar-name control, G09-G16 governance, Access Comparison, Decision Timeline, and responsive layouts", async ({
  page,
}) => {
  fs.mkdirSync(SHOTS_DIR, { recursive: true });

  const instance = process.env.CHARTLOCK_TEST_INSTANCE;
  if (!instance || !/^[a-f0-9]{32}$/.test(instance)) {
    throw new Error("Use scripts/test-local.sh --browser");
  }
  const api = "http://127.0.0.1:18080";
  const health = await (await page.request.get(api + "/api/health")).json();
  expect(health).toMatchObject({ mode: "fixture", test_instance: instance });
  expect(typeof health.quota.nebius_calls_total).toBe("number");
  expect(typeof health.quota.gemini_calls_total).toBe("number");
  expect(typeof health.quota.meko_calls_total).toBe("number");

  await page.route("**/*", (route) =>
    [api, "http://127.0.0.1:13000"].includes(new URL(route.request().url()).origin)
      ? route.continue()
      : route.abort()
  );
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/");

  // 1. Clean P-101 start and run through full Phase 1 + Phase 2 workflow so Decision Timeline has rich real records
  await expect(page.getByRole("heading", { name: "Priya Sharma" })).toBeVisible();
  await restartCurrentPatientDemo(page);

  // Pre-sharing Pharmacy check -> History unresolved (recorded Before sharing snapshot)
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Pharmacy" })
    .click();
  await page.getByRole("button", { name: "Check shared history" }).click();
  await expect(page.getByRole("heading", { name: "History unresolved" })).toBeVisible();

  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Doctor" })
    .click();
  await page.getByRole("button", { name: "Compare notes" }).click();
  await page.getByRole("button", { name: "Review what to share" }).click();
  await page.getByRole("button", { name: "Approve and share" }).click();
  expect(runWorker()).toBe(0);
  await expect(page.getByRole("heading", { name: "Shared with Pharmacy", exact: true })).toBeVisible({
    timeout: 15_000,
  });

  // Pharmacy fresh check -> Review required
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Pharmacy" })
    .click();
  await page.getByRole("button", { name: "Check shared history" }).click();
  await expect(page.getByRole("heading", { name: "Review required" })).toBeVisible();

  // Clinical saves handoff, loads signed addendum, proposes & approves withdrawal
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Doctor" })
    .click();
  await page.getByRole("button", { name: "Save handoff note" }).click();
  await expect(page.getByText("Handoff saved and verified")).toBeVisible();
  await page.getByRole("button", { name: "Load signed correction" }).click();
  await page.getByRole("button", { name: "Review correction" }).click();
  await page.getByRole("button", { name: "Approve removal" }).click();
  expect(runWorker()).toBe(0);
  await expect(
    page.getByRole("heading", { name: "Pharmacy can no longer use the earlier report" })
  ).toBeVisible({ timeout: 15_000 });

  // Pharmacy re-checks after withdrawal -> Earlier report withdrawn
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Pharmacy" })
    .click();
  await page.getByRole("button", { name: "Check shared history" }).click();
  await expect(
    page.getByRole("heading", { name: "Earlier report removed · History still unclear" })
  ).toBeVisible();

  // Clinical saves revised handoff
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Doctor" })
    .click();
  await page.getByRole("button", { name: "Prepare updated handoff" }).click();
  await expect(page.getByText("Revised handoff saved and verified")).toBeVisible();

  // 2. Switch to similar-name control P-102 (Priya V. Sharma) -> family history only, completely unaffected by P-101!
  await page
    .getByRole("navigation", { name: "Select synthetic patient" })
    .getByRole("button", { name: /Priya V\. Sharma/i })
    .click();
  await expect(page.getByRole("heading", { name: "Priya V. Sharma" })).toBeVisible();
  await expect(page.getByText("Similar-name control · Family history only")).toHaveCount(0);
  await expect(page.getByText("Born 4 Nov 1986")).toBeVisible();
  await expect(page.getByRole("button", { name: "Load signed correction" })).toHaveCount(0);
  expect(await page.content()).not.toContain(PRIVATE_MARKER_P101);
  expect(await page.content()).not.toContain(PRIVATE_MARKER_P102);

  // Open P-102's ER note drawer -> verify P-102's independent private marker & family history wording
  await page.getByRole("button", { name: "Read original note" }).nth(1).click();
  const p102Dialog = page.getByRole("dialog", { name: /Emergency Department Intake Note/i });
  await expect(p102Dialog).toBeVisible();
  await expect(p102Dialog.getByText(PRIVATE_MARKER_P102, { exact: false })).toBeVisible();
  await expect(p102Dialog.getByText(/family history only/i)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(p102Dialog).toHaveCount(0);

  // Compare notes on P-102 -> family history MUST NOT become a personal reaction or shared-care proposal
  await page.getByRole("button", { name: "Compare notes" }).click();
  await expect(
    page.getByText("The reaction was reported for a family member")
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "Approve and share" })).toHaveCount(0);
  await assertNoHorizontalOverflow(page, "1440 P-102 clinical control");
  await fullPageShot(page, "p3-01-p102-family-history-control-1440.png");

  // Pharmacy on P-102 stays History unresolved (unaffected by P-101)
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Pharmacy" })
    .click();
  await expect(page.getByRole("heading", { name: "Priya V. Sharma" })).toBeVisible();
  await page.getByRole("button", { name: "Check shared history" }).click();
  await expect(page.getByRole("heading", { name: "History unresolved" })).toBeVisible();
  const p102PharmHtml = await page.content();
  expect(p102PharmHtml).not.toContain(PRIVATE_MARKER_P101);
  expect(p102PharmHtml).not.toContain(PRIVATE_MARKER_P102);
  expect(p102PharmHtml.toLowerCase()).not.toContain("family history");
  expect(p102PharmHtml.toLowerCase()).not.toContain("mother");

  // Billing on P-102 shows CLM-102-4419 (never CLM-101-8842 or clinical family history) + G13 client role spoof check
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Billing" })
    .click();
  await expect(page.getByRole("heading", { name: "Priya V. Sharma" })).toBeVisible();
  await expect(page.getByText("CLM-102-4419")).toBeVisible();
  const p102BillHtml = await page.content();
  expect(p102BillHtml).not.toContain("CLM-101-8842");
  expect(p102BillHtml).not.toContain(PRIVATE_MARKER_P102);
  expect(p102BillHtml.toLowerCase()).not.toContain("family history");
  expect(p102BillHtml.toLowerCase()).not.toContain("mother");

  // Trigger a real Billing gateway denial on P-101 so Billing timeline shows blocked-before-retrieval
  await page
    .getByRole("navigation", { name: "Select synthetic patient" })
    .getByRole("button", { name: /Priya Sharma P-101/i })
    .click();
  await expect(page.getByText("CLM-101-8842")).toBeVisible();
  await page.getByRole("button", { name: "Check access" }).click();
  await expect(
    page.getByText("Billing can view the claim. Clinical notes are private.")
  ).toBeVisible();

  // G13 + Privileged endpoint guard from an ordinary Billing browser session:
  const spoofCheck = await page.evaluate(async (apiUrl) => {
    const clinRes = await fetch(`${apiUrl}/api/clinical/patients/P-101/workspace?role=clinical`, {
      credentials: "include",
      headers: { "X-ChartLock-Role": "clinical" },
    });
    const cmpRes = await fetch(`${apiUrl}/api/demo/access-comparison/P-101`, {
      method: "POST",
      credentials: "include",
      headers: { "X-ChartLock-Demo-Comparison": "authorized" },
    });
    return { clinStatus: clinRes.status, cmpStatus: cmpRes.status };
  }, api);
  expect(spoofCheck.clinStatus).toBe(403);
  expect(spoofCheck.cmpStatus).toBe(403);

  // 3. Ordinary Billing user opening Access Comparison sees ONLY the authorization gate (zero privileged data!)
  await page
    .getByRole("navigation", { name: "Workspace sections" })
    .getByRole("button", { name: "Compare roles" })
    .click();
  await expect(
    page.getByRole("heading", { name: "Compare Clinical, Pharmacy, and Billing side by side" })
  ).toBeVisible();
  await expect(page.getByText("3 separate sign-ins")).toHaveCount(0);
  expect(await page.content()).not.toContain(PRIVATE_MARKER_P101);

  // Start read-only comparison (explicit server session switch to demo_comparator)
  await page.getByRole("button", { name: "Start read-only comparison" }).click();
  await expect(page.getByText("3 separate sign-ins")).toBeVisible({ timeout: 10_000 });
  await expect(page.getByText("Clinical reads: 0").first()).toBeVisible();
  await expect(page.getByText("Meko calls: 0").first()).toBeVisible();
  const cmp101Html = await page.content();
  expect(cmp101Html).not.toContain(PRIVATE_MARKER_P101);
  expect(cmp101Html).not.toContain(PRIVATE_MARKER_P102);
  await assertNoHorizontalOverflow(page, "1440 Access Comparison P-101");
  await fullPageShot(page, "p3-02-access-comparison-p101-1440.png");

  // Switch patient inside Access Comparison to P-102 -> verify G09 P-101-only clinician is Blocked (403)
  await page
    .getByRole("navigation", { name: "Select synthetic patient" })
    .getByRole("button", { name: /Priya V\. Sharma/i })
    .click();
  await expect(page.getByText("Access check · Blocked (403 · G09)")).toBeVisible({ timeout: 10_000 });
  await expect(page.getByText("CLM-102-4419")).toBeVisible();
  await assertNoHorizontalOverflow(page, "1440 Access Comparison P-102");
  await fullPageShot(page, "p3-03-access-comparison-p102-1440.png");

  // Tablet & Mobile Access Comparison checks (mobile shows 1 role at a time with same authorized evidence!)
  await page.setViewportSize({ width: 1024, height: 768 });
  await page.waitForTimeout(120);
  await assertNoHorizontalOverflow(page, "1024 Access Comparison");
  await fullPageShot(page, "p3-04-access-comparison-1024.png");

  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(120);
  await expect(page.getByRole("tablist", { name: "Select role column" })).toBeVisible();
  await page.getByRole("tab", { name: "Billing" }).click();
  await expect(page.getByText("Blocked from clinical notes before retrieval (G02)")).toBeVisible();
  await assertNoHorizontalOverflow(page, "390 Access Comparison mobile");
  await fullPageShot(page, "p3-05-access-comparison-390.png");

  // 4. Decision Timeline (Clinical on P-101: snapshots, unaffected P-102 control, artifact download, historical replay)
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.getByRole("button", { name: "Back to patient chart" }).click();
  await expect(page.getByRole("heading", { name: "Priya V. Sharma" })).toBeVisible({ timeout: 10_000 });
  await page
    .getByRole("navigation", { name: "Select synthetic patient" })
    .getByRole("button", { name: /Priya Sharma P-101/i })
    .click();
  await expect(page.getByRole("heading", { name: "Priya Sharma" })).toBeVisible({ timeout: 10_000 });
  await page
    .getByRole("navigation", { name: "Workspace sections" })
    .getByRole("button", { name: "Decisions" })
    .click();

  await expect(
    page.getByRole("heading", { name: /Decisions & Chart Assessment/i })
  ).toBeVisible({ timeout: 10_000 });
  await expect(page.getByText("Saved history · AI was not run again")).toBeVisible();
  await expect(page.getByText(/What stayed the same · Priya V\. Sharma \(P-102\)/i)).toBeVisible();
  await expect(
    page.getByText("Offline demo · Saved locally").first()
  ).toBeVisible();

  // Switch through all 3 snapshots (Before sharing, After sharing, After correction)
  const snapTabs = page.getByRole("tablist", { name: "Timeline snapshots" });
  await snapTabs.getByRole("tab", { name: "Before sharing" }).click();
  await expect(page.getByText("Earlier stage")).toBeVisible();
  await snapTabs.getByRole("tab", { name: "After sharing" }).click();
  await expect(page.getByText(/Review required/i).first()).toBeVisible();
  await snapTabs.getByRole("tab", { name: "After correction" }).click();
  await expect(page.getByText(/Signed addendum withdrew earlier report/i)).toBeVisible();

  // G04 positive control in UI: Verify & open clinical artifact
  await page.getByRole("button", { name: /Check and open file/i }).first().click();
  await expect(page.getByText(/File fingerprint \(SHA-256\):/i).first()).toBeVisible();
  const timelineHtml = await page.content();
  expect(timelineHtml).not.toContain(PRIVATE_MARKER_P101);
  expect(timelineHtml).not.toContain("CLM-101-8842");

  await assertNoHorizontalOverflow(page, "1440 Decision Timeline Clinical");
  await fullPageShot(page, "p3-06-decision-timeline-clinical-1440.png");

  // Tablet & Mobile Decision Timeline
  await page.setViewportSize({ width: 1024, height: 768 });
  await page.waitForTimeout(120);
  await assertNoHorizontalOverflow(page, "1024 Decision Timeline");
  await fullPageShot(page, "p3-07-decision-timeline-1024.png");

  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(120);
  await assertNoHorizontalOverflow(page, "390 Decision Timeline");
  await fullPageShot(page, "p3-08-decision-timeline-390.png");

  // 5. Billing Decision Timeline shows gateway denial before retrieval (and zero clinical notes!)
  await page.setViewportSize({ width: 1440, height: 900 });
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Billing" })
    .click();
  await expect(
    page.getByRole("heading", { name: /Decisions & Chart Assessment/i })
  ).toBeVisible();
  await expect(page.getByText("Blocked before opening the record").first()).toBeVisible();
  const billingTlHtml = await page.content();
  expect(billingTlHtml).not.toContain(PRIVATE_MARKER_P101);
  expect(billingTlHtml).not.toContain("Emergency Department Intake Note");
  await fullPageShot(page, "p3-09-decision-timeline-billing-1440.png");

  // 6. G09 interactive P-101-only clinician test (only P-101 shown, P-102 hidden & 403)
  await page
    .getByRole("button", { name: "Demo options" })
    .filter({ visible: true })
    .first()
    .click();
  await page.getByRole("menuitem", { name: /Switch to doctor for P-101 only/i }).click();
  await expect(page.getByText("Dr. Rohan Deshmukh, MD")).toBeVisible({ timeout: 10_000 });
  const patientButtons = page
    .getByRole("navigation", { name: "Select synthetic patient" })
    .getByRole("button");
  await expect(patientButtons).toHaveCount(1);
  await expect(patientButtons.first()).toContainText("P-101");
  await expect(page.getByText(/What stayed the same · Priya V\. Sharma/i)).toHaveCount(0);
  const g09Status = await page.evaluate(async (apiUrl) => {
    const res = await fetch(`${apiUrl}/api/clinical/patients/P-102/workspace`, {
      credentials: "include",
    });
    return res.status;
  }, api);
  expect(g09Status).toBe(403);

  // 7. Race-safety check: switching from P-101 to P-102 while P-101 workspace fetch is delayed
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Doctor" })
    .click();
  await expect(page.getByText("Dr. Meera Nair, MD")).toBeVisible({ timeout: 10_000 });
  await page
    .getByRole("navigation", { name: "Workspace sections" })
    .getByRole("button", { name: "Patient chart" })
    .click();
  await expect(page.getByRole("heading", { name: "Priya Sharma" })).toBeVisible();

  let releaseSlowP101!: () => void;
  const slowP101Barrier = new Promise<void>((resolve) => {
    releaseSlowP101 = resolve;
  });
  let interceptedP101 = false;
  await page.route(
    "**/api/clinical/patients/P-101/workspace",
    async (route) => {
      interceptedP101 = true;
      await slowP101Barrier;
      try {
        await route.continue();
      } catch {
        // Already aborted by patient switch AbortController
      }
    },
    { times: 1 }
  );

  // Switch to P-102 -> then immediately trigger slow P-101 fetch -> switch back to P-102 BEFORE P-101 resolves!
  await page
    .getByRole("navigation", { name: "Select synthetic patient" })
    .getByRole("button", { name: /Priya V\. Sharma/i })
    .click();
  await expect(page.getByRole("heading", { name: "Priya V. Sharma" })).toBeVisible();

  await page
    .getByRole("navigation", { name: "Select synthetic patient" })
    .getByRole("button", { name: /Priya Sharma P-101/i })
    .click();
  await expect.poll(() => interceptedP101).toBe(true);

  await page
    .getByRole("navigation", { name: "Select synthetic patient" })
    .getByRole("button", { name: /Priya V\. Sharma/i })
    .click();
  await expect(page.getByRole("heading", { name: "Priya V. Sharma" })).toBeVisible();

  // Release delayed P-101 response; UI MUST stay strictly on Priya V. Sharma (P-102)!
  releaseSlowP101();
  await page.waitForTimeout(300);
  await expect(page.getByRole("heading", { name: "Priya V. Sharma" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Priya Sharma", exact: true })).toHaveCount(0);
});
