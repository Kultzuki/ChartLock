import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { expect, test, type Page } from "@playwright/test";

const SHOTS_DIR = path.resolve(__dirname, "../../../docs/phase-2");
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
  await expect(page.getByText("Approved. Waiting for sharing to finish.")).toBeVisible();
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

  // Billing independent claim check (record ID before correction)
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Billing" })
    .click();
  await expect(page.getByText("CLM-101-8842")).toBeVisible();
  await expect(page.getByText("Current · Unchanged")).toBeVisible();
  await page.getByText("Independent claim record details").click();
  const billingRecordBefore = await page
    .locator("dt, div")
    .filter({ hasText: /^Record ID:/ })
    .first()
    .innerText();

  // Back to Clinical -> Save cited handoff for v1
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Clinical" })
    .click();
  await expect(page.getByRole("button", { name: "Save clinical handoff" })).toBeEnabled();
  await page.getByRole("button", { name: "Save clinical handoff" }).click();
  await expect(page.getByText("Handoff saved and verified")).toBeVisible();

  // Step 2: Load signed clinical addendum & inspect clinical-only details in SourceNoteDrawer
  await page.getByRole("button", { name: "Load signed addendum" }).click();
  await expect(page.getByRole("button", { name: "Read signed addendum" })).toBeVisible();
  await page.getByRole("button", { name: "Read signed addendum" }).click();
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

  await reviewRegion.locator("summary", { hasText: "Inspect exact shared data" }).click();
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
  await page.getByRole("button", { name: /Don’t withdraw/i }).click();
  await expect(page.getByText("You declined the withdrawal draft")).toBeVisible();

  // Re-propose withdrawal (allocates v3 safely) and approve!
  await page.getByRole("button", { name: "Review correction again" }).click();
  await page.getByRole("button", { name: "Approve withdrawal" }).click();

  // Step 4: Visible "Update pending" interval + What changed? summary
  await expect(
    page.getByRole("heading", { name: "Update pending — earlier report blocked immediately." })
  ).toBeVisible();
  const whatChangedRegion = page.getByRole("region", { name: "What changed after correction" });
  await expect(whatChangedRegion).toBeVisible();
  await expect(whatChangedRegion.getByText("Original reaction report").first()).toBeVisible();
  await expect(whatChangedRegion.getByText("Withdrawn").first()).toBeVisible();
  await expect(whatChangedRegion.getByText("Outdated").first()).toBeVisible();
  await expect(whatChangedRegion.getByText("Unchanged").first()).toBeVisible();
  await expect(whatChangedRegion.getByText("Preserved").first()).toBeVisible();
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

  // Pharmacy fresh check -> Earlier report withdrawn · History unresolved + replay own outdated alert
  await page.getByRole("button", { name: "Check shared history" }).click();
  await expect(
    page.getByRole("heading", { name: "Earlier report withdrawn · History unresolved" })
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
    name: /Inspect outdated alert \(Historical\)/i,
  });
  await expect(pharmReplayBtn).toBeVisible();
  await pharmReplayBtn.click();
  const pharmReplayDialog = page.getByRole("dialog");
  await expect(pharmReplayDialog.getByText("Historical — Not current")).toBeVisible();
  await expect(pharmReplayDialog.getByText("No live AI rerun")).toBeVisible();
  await expect(pharmReplayDialog.getByText("Medical record versions used")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(pharmReplayDialog).toHaveCount(0);
  await expect(pharmReplayBtn).toBeFocused();

  // Step 6: Clinical prepares revised handoff + inspects Historical Replay of outdated clinical handoff
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Clinical" })
    .click();
  await expect(
    page.getByRole("heading", { name: "Earlier report withdrawn from shared care" })
  ).toBeVisible();
  await page.getByRole("button", { name: "Prepare revised handoff" }).click();
  await expect(page.getByText("Revised handoff saved and verified")).toBeVisible();
  await expect(whatChangedRegion.getByText("Updated after verification").first()).toBeVisible();
  await assertNoHorizontalOverflow(page, "1440 complete");
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p2-04-what-changed-complete-1440.png"),
    fullPage: true,
  });

  // Open Historical Replay from What changed? table for the outdated Clinical handoff
  const inspectButtons = whatChangedRegion.getByRole("button", { name: "Inspect historical" });
  await expect(inspectButtons).toHaveCount(2);
  const handoffReplayTrigger = inspectButtons.nth(1);
  await handoffReplayTrigger.click();
  const replayDialog = page.getByRole("dialog");
  await expect(replayDialog.getByText("Historical — Not current")).toBeVisible();
  await expect(replayDialog.getByText("No live AI rerun")).toBeVisible();
  await expect(replayDialog.getByText("Why this decision is now outdated")).toBeVisible();
  await expect(replayDialog.getByText("Medical record versions used")).toBeVisible();
  await expect(replayDialog.getByText("Stored hashes verified")).toBeVisible();
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p2-05-historical-replay-drawer-1440.png"),
  });
  await page.keyboard.press("Escape");
  await expect(replayDialog).toHaveCount(0);
  await expect(handoffReplayTrigger).toBeFocused();

  // Step 7: Billing control unchanged (exact same decision record ID, zero clinical/family details)
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Billing" })
    .click();
  await expect(page.getByText("Current · Unchanged")).toBeVisible();
  await page.getByText("Independent claim record details").click();
  const billingRecordAfter = await page
    .locator("dt, div")
    .filter({ hasText: /^Record ID:/ })
    .first()
    .innerText();
  expect(billingRecordAfter).toBe(billingRecordBefore);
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
