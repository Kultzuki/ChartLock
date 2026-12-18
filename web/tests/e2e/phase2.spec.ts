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
const PRIVATE_MARKER = "PRIVATE-SYNTH-P101-MARKER-7429";

async function assertNoHorizontalOverflow(page: Page, label: string) {
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth
  );
  expect(overflow, `Horizontal overflow detected at ${label}`).toBe(false);
}

async function restartDemo(page: Page) {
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

test("Phase 2 correction workflow: addendum, withdrawal review, update pending, What changed?, historical replay, revised handoff, and unaffected billing", async ({
  page,
}) => {
  fs.mkdirSync(SHOTS_DIR, { recursive: true });

  const instance = process.env.CHARTLOCK_TEST_INSTANCE;
  if (!instance || !/^[a-f0-9]{32}$/.test(instance)) {
    throw new Error("Use scripts/test-local.sh --browser");
  }
  const api = "http://127.0.0.1:18080";
  await page.route("**/*", (route) =>
    [api, "http://127.0.0.1:13000"].includes(new URL(route.request().url()).origin)
      ? route.continue()
      : route.abort()
  );
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Priya Sharma" })).toBeVisible();

  // Start clean
  await restartDemo(page);

  // Step 1: Reproduce & bind v1 (Clinical -> Publish -> Pharmacy -> Billing control -> Clinical handoff)
  await page.getByRole("button", { name: "Compare notes" }).click();
  await page.getByRole("button", { name: "Review what to share" }).click();
  await page.getByRole("button", { name: "Approve and share" }).click();
  await expect(page.getByText("Approved. Sending the summary to Pharmacy.")).toBeVisible();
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

  // Billing independent claim check (record ID before correction — honest status, not hardcoded "Unchanged")
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Billing" })
    .click();
  await expect(page.getByText("CLM-101-8842")).toBeVisible();
  await expect(page.getByText("Up to date")).toBeVisible();
  await page.getByText("Claim details and checks").click();
  const billingRecordBefore = await page
    .locator("dt, div")
    .filter({ hasText: /^Record ID:/ })
    .first()
    .innerText();
  await expect(page.getByText("Medical records used: 0")).toBeVisible();

  // Back to Clinical -> Save cited handoff for v1
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Clinical" })
    .click();
  await expect(page.getByRole("button", { name: "Save handoff note" })).toBeEnabled();
  await page.getByRole("button", { name: "Save handoff note" }).click();
  await expect(page.getByText("Handoff saved and verified")).toBeVisible();

  // Step 2: Load signed clinical addendum & inspect clinical-only details in SourceNoteDrawer
  await page.getByRole("button", { name: "Load signed correction" }).click();
  await expect(page.getByRole("button", { name: "Read signed correction" })).toBeVisible();
  await page.getByRole("button", { name: "Read signed correction" }).click();
  const addendumDialog = page.getByRole("dialog", { name: /Signed Clinical Addendum/i });
  await expect(addendumDialog).toBeVisible();
  await expect(addendumDialog.getByText(/patient's mother/i)).toBeVisible();
  await expect(addendumDialog.getByText(/Dr\. Elena Vance/i)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(addendumDialog).toHaveCount(0);

  // Step 3: Propose withdrawal -> inspect canonical JSON for zero family leakage -> reject once -> re-propose -> approve
  await page.getByRole("button", { name: "Review correction" }).click();
  const reviewRegion = page.getByRole("region", { name: "What Pharmacy will see" });
  await expect(reviewRegion).toBeVisible();
  await expect(reviewRegion.getByText("Family details and signature stay private.")).toBeVisible();

  await reviewRegion.locator("summary", { hasText: "See exactly what is shared" }).click();
  const withdrawalCanonical = await page.getByTestId("canonical").innerText();
  expect(withdrawalCanonical.toLowerCase()).not.toContain("mother");
  expect(withdrawalCanonical.toLowerCase()).not.toContain("family");
  expect(withdrawalCanonical.toLowerCase()).not.toContain("vance");
  expect(withdrawalCanonical).not.toContain(PRIVATE_MARKER);
  expect(JSON.parse(withdrawalCanonical)).toMatchObject({
    kind: "reaction_withdrawn",
    verification: "entered_in_error",
  });

  // Reject first draft -> leaves v1 and decisions active
  await page.getByRole("button", { name: /Keep earlier report/i }).click();
  await expect(page.getByText("You chose to keep the earlier report")).toBeVisible();

  // Re-propose withdrawal (allocates v3 safely) and approve!
  await page.getByRole("button", { name: "Review correction again" }).click();
  await page.getByRole("button", { name: "Approve removal" }).click();

  // Step 4: Visible "Update pending" interval + What changed? summary (no Billing claim ID in Clinical!)
  await expect(
    page.getByRole("heading", { name: "The earlier report is blocked while Pharmacy gets the correction." })
  ).toBeVisible();
  const whatChangedRegion = page.getByRole("region", { name: "What changed after correction" });
  await expect(whatChangedRegion).toBeVisible();
  await expect(whatChangedRegion.getByText("Original reaction report").first()).toBeVisible();
  await expect(whatChangedRegion.getByText("Withdrawn").first()).toBeVisible();
  await expect(whatChangedRegion.getByText("Outdated").first()).toBeVisible();
  await expect(whatChangedRegion.getByText("Verify in Billing").first()).toBeVisible();
  await expect(whatChangedRegion.getByText("Preserved").first()).toBeVisible();
  expect(await page.content()).not.toContain("CLM-101-8842");
  await expect(
    whatChangedRegion.getByText(/does not establish that Amoxicillin\/clavulanate is safe/i)
  ).toBeVisible();
  await assertNoHorizontalOverflow(page, "1440 update pending");
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p2-01-update-pending-what-changed-1440.png"),
    fullPage: true,
  });

  // Switch to Pharmacy during pending interval -> MUST see Update pending (never v1) and zero family details
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Pharmacy" })
    .click();
  await expect(page.getByRole("heading", { name: "Update pending" })).toBeVisible();
  const pharmPendingHtml = await page.content();
  expect(pharmPendingHtml.toLowerCase()).not.toContain("mother");
  expect(pharmPendingHtml.toLowerCase()).not.toContain("vance");
  expect(pharmPendingHtml).not.toContain(PRIVATE_MARKER);
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p2-02-pharmacy-update-pending-1440.png"),
    fullPage: true,
  });

  // Step 5: Publish & verify withdrawal via separate worker
  expect(runWorker()).toBe(0);

  // Verify the gap state in Pharmacy AFTER verified withdrawal and BEFORE fresh check:
  // Historical outdated alert is separated; active evaluation does NOT show stale "Review required".
  await page.reload();
  await expect(
    page.getByRole("heading", { name: "The correction arrived. Check again." })
  ).toBeVisible({ timeout: 10_000 });
  await expect(page.getByRole("heading", { name: "Review required" })).toHaveCount(0);
  await expect(page.getByText("Out of date", { exact: true })).toBeVisible();
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p2r-pharmacy-recheck-gap-1440.png"),
    fullPage: true,
  });

  // Pharmacy fresh check -> Earlier report removed · History still unclear + replay own outdated alert
  await page.getByRole("button", { name: "Check shared history" }).click();
  await expect(
    page.getByRole("heading", { name: "Earlier report removed · History still unclear" })
  ).toBeVisible();
  const pharmWithdrawnHtml = await page.content();
  expect(pharmWithdrawnHtml.toLowerCase()).not.toContain("mother");
  expect(pharmWithdrawnHtml.toLowerCase()).not.toContain("vance");
  expect(pharmWithdrawnHtml).not.toContain(PRIVATE_MARKER);
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p2-03-pharmacy-withdrawn-1440.png"),
    fullPage: true,
  });

  // Pharmacy historical replay of its own outdated alert (no clinical notes!)
  const pharmReplayBtn = page.getByRole("button", {
    name: /View earlier alert/i,
  });
  await expect(pharmReplayBtn).toBeVisible();
  await pharmReplayBtn.click();
  const pharmReplayDialog = page.getByRole("dialog");
  await expect(pharmReplayDialog.getByText("Past decision · No longer current")).toBeVisible();
  await expect(pharmReplayDialog.getByText("AI was not run again")).toBeVisible();
  await expect(pharmReplayDialog.getByText("Records used at the time")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(pharmReplayDialog).toHaveCount(0);
  await expect(pharmReplayBtn).toBeFocused();

  // Step 6: Clinical prepares revised handoff + inspects Historical Replay of outdated clinical handoff
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Clinical" })
    .click();
  await expect(
    page.getByRole("heading", { name: "Pharmacy can no longer use the earlier report" })
  ).toBeVisible();
  await page.getByRole("button", { name: "Prepare updated handoff" }).click();
  await expect(page.getByText("Revised handoff saved and verified")).toBeVisible();
  await expect(whatChangedRegion.getByText("Updated after verification").first()).toBeVisible();
  await assertNoHorizontalOverflow(page, "1440 complete");
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p2-04-what-changed-complete-1440.png"),
    fullPage: true,
  });

  // Open Historical Replay from What changed? table for the outdated Clinical handoff
  const inspectButtons = whatChangedRegion.getByRole("button", { name: "View past decision" });
  await expect(inspectButtons).toHaveCount(2);
  const handoffReplayTrigger = inspectButtons.nth(1);
  await handoffReplayTrigger.click();
  const replayDialog = page.getByRole("dialog");
  await expect(replayDialog.getByText("Past decision · No longer current")).toBeVisible();
  await expect(replayDialog.getByText("AI was not run again")).toBeVisible();
  await expect(replayDialog.getByText("Why this decision is out of date")).toBeVisible();
  await expect(replayDialog.getByText("Records used at the time")).toBeVisible();
  await expect(replayDialog.getByText("Saved record checked for changes")).toBeVisible();
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p2-05-historical-replay-drawer-1440.png"),
  });
  await page.keyboard.press("Escape");
  await expect(replayDialog).toHaveCount(0);
  await expect(handoffReplayTrigger).toBeFocused();

  // Step 7: Billing control unchanged (exact same decision record ID, verified same record, zero clinical/family details)
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Billing" })
    .click();
  await expect(page.getByText("Up to date")).toBeVisible();
  await expect(page.getByText(/Same result \(\d+ checks\)/)).toBeVisible();
  await page.getByText("Claim details and checks").click();
  const billingRecordAfter = await page
    .locator("dt, div")
    .filter({ hasText: /^Record ID:/ })
    .first()
    .innerText();
  expect(billingRecordAfter).toBe(billingRecordBefore);
  await expect(page.getByText("Medical records used: 0")).toBeVisible();
  // Verify Billing can replay its own claim decision cleanly
  await page.getByRole("button", { name: "View claim details" }).click();
  const billingReplayDialog = page.getByRole("dialog");
  await expect(billingReplayDialog.getByText("Saved record checked for changes")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(billingReplayDialog).toHaveCount(0);
  const billingHtml = await page.content();
  expect(billingHtml.toLowerCase()).not.toContain("mother");
  expect(billingHtml.toLowerCase()).not.toContain("vance");
  expect(billingHtml).not.toContain(PRIVATE_MARKER);
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p2-06-billing-unchanged-1440.png"),
    fullPage: true,
  });

  // Step 8: Tablet (1024px) and Mobile (390px) responsive checks on Clinical What changed?
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Clinical" })
    .click();
  await expect(whatChangedRegion).toBeVisible();

  await page.setViewportSize({ width: 1024, height: 768 });
  await page.waitForTimeout(150);
  await assertNoHorizontalOverflow(page, "1024x768 What changed");
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p2-07-what-changed-1024.png"),
    fullPage: true,
  });

  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(150);
  await assertNoHorizontalOverflow(page, "390x844 What changed");
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p2-08-what-changed-390.png"),
    fullPage: true,
  });
});

test("Phase 2 repair browser regressions: empty What changed?, out-of-order replay, and delayed Pharmacy response across role switch", async ({
  page,
}) => {
  fs.mkdirSync(SHOTS_DIR, { recursive: true });

  const instance = process.env.CHARTLOCK_TEST_INSTANCE;
  if (!instance || !/^[a-f0-9]{32}$/.test(instance)) {
    throw new Error("Use scripts/test-local.sh --browser");
  }
  const api = "http://127.0.0.1:18080";
  await page.route("**/*", (route) =>
    [api, "http://127.0.0.1:13000"].includes(new URL(route.request().url()).origin)
      ? route.continue()
      : route.abort()
  );
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "Priya Sharma" })).toBeVisible();

  // 1. Empty-decisions What changed?: publish v1 and load addendum BEFORE Pharmacy, handoff, or Billing
  await restartDemo(page);
  await page.getByRole("button", { name: "Compare notes" }).click();
  await page.getByRole("button", { name: "Review what to share" }).click();
  await page.getByRole("button", { name: "Approve and share" }).click();
  expect(runWorker()).toBe(0);
  await expect(page.getByRole("heading", { name: "Shared with Pharmacy", exact: true })).toBeVisible({
    timeout: 15_000,
  });
  await page.getByRole("button", { name: "Load signed correction" }).click();
  const whatChangedRegion = page.getByRole("region", { name: "What changed after correction" });
  await expect(whatChangedRegion).toBeVisible();
  await expect(whatChangedRegion.getByText("No prior alert").first()).toBeVisible();
  await expect(whatChangedRegion.getByText("No prior handoff").first()).toBeVisible();
  await expect(whatChangedRegion.getByText("Verify in Billing").first()).toBeVisible();
  await expect(whatChangedRegion.getByText("Review required")).toHaveCount(0);
  expect(await page.content()).not.toContain("CLM-101-8842");
  await assertNoHorizontalOverflow(page, "1440 empty What changed");
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p2r-empty-what-changed-1440.png"),
    fullPage: true,
  });

  // 2. Delayed Pharmacy reconcile response across role switch must NOT overwrite Clinical state
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Pharmacy" })
    .click();
  await expect(page.getByRole("button", { name: "Check shared history" })).toBeVisible();

  let releaseSlowPharmacy!: () => void;
  const slowPharmacyBarrier = new Promise<void>((resolve) => {
    releaseSlowPharmacy = resolve;
  });
  let sawSlowPharmacy = false;
  await page.route(
    "**/api/pharmacy/patients/P-101/reconcile",
    async (route) => {
      sawSlowPharmacy = true;
      await slowPharmacyBarrier;
      try {
        await route.continue();
      } catch {
        // Request may already be aborted by the session switch AbortController.
      }
    },
    { times: 1 }
  );

  await page.getByRole("button", { name: "Check shared history" }).click();
  await expect.poll(() => sawSlowPharmacy).toBe(true);

  // Switch back to Clinical BEFORE the slow Pharmacy request resolves
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Clinical" })
    .click();
  await expect(page.getByRole("heading", { name: "Shared with Pharmacy", exact: true })).toBeVisible();

  // Release the delayed Pharmacy response and verify Clinical state stays completely intact
  releaseSlowPharmacy();
  await page.waitForTimeout(300);
  await expect(page.getByRole("heading", { name: "Shared with Pharmacy", exact: true })).toBeVisible();
  await expect(page.getByText("Shared history is unavailable")).toHaveCount(0);

  // 3. Out-of-order Historical Replay responses: delayed first replay must NOT overwrite newer replay
  // Complete Pharmacy + handoff + withdrawal so we have 2 distinct replayable historical decisions
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Pharmacy" })
    .click();
  await page.getByRole("button", { name: "Check shared history" }).click();
  await expect(page.getByRole("heading", { name: "Review required" })).toBeVisible();

  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Clinical" })
    .click();
  await page.getByRole("button", { name: "Save handoff note" }).click();
  await expect(page.getByText("Handoff saved and verified")).toBeVisible();
  await page.getByRole("button", { name: "Review correction" }).click();
  await page.getByRole("button", { name: "Approve removal" }).click();
  expect(runWorker()).toBe(0);
  await expect(
    page.getByRole("heading", { name: "Pharmacy can no longer use the earlier report" })
  ).toBeVisible({ timeout: 15_000 });

  const inspectBtns = whatChangedRegion.getByRole("button", { name: "View past decision" });
  await expect(inspectBtns).toHaveCount(2);

  let releaseFirstReplay!: () => void;
  const firstReplayBarrier = new Promise<void>((resolve) => {
    releaseFirstReplay = resolve;
  });
  let replayCallCount = 0;
  await page.route("**/api/patients/P-101/decisions/*/replay", async (route) => {
    replayCallCount += 1;
    if (replayCallCount === 1) {
      await firstReplayBarrier;
      try {
        await route.continue();
      } catch {
        // Aborted by newer replay request
      }
      return;
    }
    await route.continue();
  });

  // Trigger first replay (Pharmacy alert -> Review required), held by barrier
  await inspectBtns.nth(0).click();
  await expect.poll(() => replayCallCount).toBe(1);
  // Close drawer while first replay is in-flight, then open second replay (Clinical handoff -> Clinical handoff prepared)
  await page.keyboard.press("Escape");
  await inspectBtns.nth(1).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("heading", { name: "Clinical handoff prepared" })).toBeVisible();

  // Release delayed first replay; drawer MUST still show Clinical handoff prepared (never overwritten!)
  releaseFirstReplay();
  await page.waitForTimeout(300);
  await expect(dialog.getByRole("heading", { name: "Clinical handoff prepared" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
});
