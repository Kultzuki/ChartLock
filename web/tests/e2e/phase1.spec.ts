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
  await page.getByRole("button", { name: "Demo options" }).filter({ visible: true }).first().click();
  await page.getByRole("menuitem", { name: /Restart demo/i }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Restart demo" }).click();
  await expect(page.getByText("Two visit notes are ready to compare")).toBeVisible({
    timeout: 10_000,
  });
}

async function fullPageShot(page: Page, filename: string) {
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForTimeout(80);
  await page.screenshot({ path: path.join(SHOTS_DIR, filename), fullPage: true });
}

test("Phase 1 redesigned workspace: clinical review, privacy boundary, fresh pharmacy check, billing denial, and responsive layouts", async ({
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

  await page.route("**/*", (route) =>
    [api, "http://127.0.0.1:13000"].includes(new URL(route.request().url()).origin)
      ? route.continue()
      : route.abort()
  );
  await page.emulateMedia({ reducedMotion: "reduce" });

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/");

  // Wait for clinical workspace to load directly into P-101 Priya Sharma
  await expect(page.getByRole("heading", { name: "Priya Sharma" })).toBeVisible();
  await expect(page.getByText("Demo · Fictional patient")).toBeVisible();
  expect(await page.evaluate(() => matchMedia("(prefers-reduced-motion: reduce)").matches)).toBe(
    true
  );

  // Clean restart
  await restartDemo(page);
  await assertNoHorizontalOverflow(page, "1440 initial");
  // Private marker stays closed by default on the overview screen
  expect(await page.content()).not.toContain(PRIVATE_MARKER);

  await page.screenshot({ path: path.join(SHOTS_DIR, "01-clinical-initial-1440-viewport.png") });
  await page.screenshot({
    path: path.join(SHOTS_DIR, "01-clinical-initial-1440-full.png"),
    fullPage: true,
  });

  // Open original Emergency note drawer, verify full verbatim text + private block, and Escape focus restore
  const readButtons = page.getByRole("button", { name: "Read original note" });
  await expect(readButtons).toHaveCount(2);
  const secondReadBtn = readButtons.nth(1);
  await secondReadBtn.click();
  const sourceDialog = page.getByRole("dialog", { name: /Emergency Department Intake Note/i });
  await expect(sourceDialog).toBeVisible();
  await expect(sourceDialog.getByText(PRIVATE_MARKER, { exact: false })).toBeVisible();
  await page.screenshot({ path: path.join(SHOTS_DIR, "02-clinical-source-drawer-1440.png") });
  await page.keyboard.press("Escape");
  await expect(sourceDialog).toHaveCount(0);
  await expect(secondReadBtn).toBeFocused();

  // Role switching with a source drawer open must close drawer & leak zero private text
  await secondReadBtn.click();
  await expect(sourceDialog).toBeVisible();
  await page.getByRole("navigation", { name: "View demo as" }).getByRole("button", { name: "Pharmacy" }).dispatchEvent("click");
  await expect(sourceDialog).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Check shared history" })).toBeVisible();
  expect(await page.content()).not.toContain(PRIVATE_MARKER);

  // Switch back to Clinical
  await page.getByRole("navigation", { name: "View demo as" }).getByRole("button", { name: "Doctor" }).click();
  await expect(page.getByText("Two visit notes are ready to compare")).toBeVisible();

  // Run 1: Compare notes -> Review what to share -> Inspect canonical JSON -> Stale 409 -> Don't share
  await page.getByRole("button", { name: "Compare notes" }).click();
  await expect(page.getByText("The notes disagree about a possible reaction.")).toBeVisible();
  await page.screenshot({ path: path.join(SHOTS_DIR, "03-clinical-comparison-1440-viewport.png") });

  await page.getByRole("button", { name: "Review what to share" }).click();
  const reviewRegion = page.getByRole("region", { name: "What Pharmacy will see" });
  await expect(reviewRegion).toBeVisible();
  await expect(reviewRegion.getByText("The full visit notes stay private.")).toBeVisible();

  // Keyboard toggle for exact canonical JSON & verify byte-for-byte match
  const inspectSummary = reviewRegion.locator("summary", { hasText: "See exactly what is shared" });
  await inspectSummary.focus();
  await page.keyboard.press("Enter");
  await expect(inspectSummary).toBeFocused();
  const canonical = await page.getByTestId("canonical").innerText();
  const preview = (
    await (await page.request.get(api + "/api/clinical/patients/P-101/workspace")).json()
  ).latest_fact;
  expect(JSON.parse(canonical)).toEqual(preview.approved_payload_json);
  expect(canonical).toBe(preview.review.canonical);
  await page.keyboard.press("Enter");

  // Simulate stale preview conflict (409)
  await page.route(
    "**/facts/*/decision",
    async (route) => {
      await route.continue({
        postData: JSON.stringify({ ...route.request().postDataJSON(), expected_review: "stale" }),
      });
    },
    { times: 1 }
  );
  await page.getByRole("button", { name: "Approve and share" }).click();
  await expect(page.getByText(/The summary changed/i)).toBeVisible();
  await expect(page.getByText("Delivery status")).toHaveCount(0);
  await fullPageShot(page, "04-clinical-review-1440-full.png");

  // Decline sharing -> Pharmacy remains History unresolved
  await page.getByRole("button", { name: /Don’t share/i }).click();
  await expect(page.getByText("You declined to share this update")).toBeVisible();

  await page.getByRole("navigation", { name: "View demo as" }).getByRole("button", { name: "Pharmacy" }).click();
  await page.getByRole("button", { name: "Check shared history" }).click();
  await expect(page.getByRole("heading", { name: "History unresolved" })).toBeVisible();
  expect(await page.content()).not.toContain(PRIVATE_MARKER);
  await page.screenshot({ path: path.join(SHOTS_DIR, "05-pharmacy-unresolved-1440.png") });

  // Run 2: Restart -> Compare -> Approve & share -> Ambiguous pending -> Worker recovers -> Verified
  await page.getByRole("navigation", { name: "View demo as" }).getByRole("button", { name: "Doctor" }).click();
  await restartDemo(page);

  await page.getByRole("button", { name: "Compare notes" }).click();
  await page.getByRole("button", { name: "Review what to share" }).click();
  await page.getByRole("button", { name: "Approve and share" }).click();
  await expect(page.getByText("Approved. Sending the summary to Pharmacy.")).toBeVisible();

  const runWorker = (fault: boolean) =>
    spawnSync(path.resolve(__dirname, "../../../target/debug/chartlock-publisher"), ["--once"], {
      env: { ...process.env, CHARTLOCK_TEST_MISSING_READ: fault ? "1" : undefined },
      timeout: 8000,
    }).status;

  expect(runWorker(true)).toBe(1);
  await expect(
    page.getByText("We’re checking whether Pharmacy received the update.")
  ).toBeVisible({ timeout: 10_000 });
  await expect(page.getByRole("heading", { name: "Shared with Pharmacy", exact: true })).toHaveCount(0);
  await fullPageShot(page, "06-clinical-pending-1440.png");

  expect(runWorker(false)).toBe(0);
  await expect(page.getByRole("heading", { name: "Shared with Pharmacy", exact: true })).toBeVisible({
    timeout: 15_000,
  });
  await fullPageShot(page, "07-clinical-verified-1440-full.png");

  // Open Activity drawer and capture screenshot
  await page.getByRole("button", { name: "View activity" }).click();
  const activityDialog = page.getByRole("dialog", { name: "Recent activity" });
  await expect(activityDialog).toBeVisible();
  await expect(activityDialog.getByRole("list")).toBeVisible();
  await page.screenshot({ path: path.join(SHOTS_DIR, "08-activity-drawer-1440.png") });
  await page.keyboard.press("Escape");
  await expect(activityDialog).toHaveCount(0);

  // Switch to Pharmacy -> fresh check -> Review required
  await page.getByRole("button", { name: "Open Pharmacy demo" }).click();
  await page.getByRole("button", { name: "Check shared history" }).click();
  await expect(page.getByRole("heading", { name: "Review required" })).toBeVisible();
  await page.getByText("How this check works").click();
  await expect(page.getByText(/RULE-BETA-LACTAM-V1/).first()).toBeVisible();
  expect(await page.content()).not.toContain(PRIVATE_MARKER);
  await page.screenshot({
    path: path.join(SHOTS_DIR, "09-pharmacy-review-required-1440.png"),
    fullPage: true,
  });

  // Switch to Billing -> Authorized claim status + Check access denial + zero private marker
  await page.getByRole("navigation", { name: "View demo as" }).getByRole("button", { name: "Billing" }).click();
  await expect(page.getByText("CLM-101-8842")).toBeVisible();
  await page.getByRole("button", { name: "Check access" }).click();
  await expect(
    page.getByText("Billing can view the claim. Clinical notes are private.")
  ).toBeVisible();
  expect(await page.content()).not.toContain(PRIVATE_MARKER);
  await page.screenshot({
    path: path.join(SHOTS_DIR, "10-billing-allow-deny-1440.png"),
    fullPage: true,
  });

  // Responsive viewport checks: 1280x720, 1024x768, 768x1024, 390x844, 360x800
  await page.getByRole("navigation", { name: "View demo as" }).getByRole("button", { name: "Doctor" }).click();
  await expect(page.getByRole("heading", { name: "Shared with Pharmacy", exact: true })).toBeVisible();

  for (const vp of [
    { width: 1280, height: 720, name: "11-clinical-1280" },
    { width: 1024, height: 768, name: "12-clinical-1024" },
    { width: 768, height: 1024, name: "13-clinical-768" },
  ]) {
    await page.setViewportSize({ width: vp.width, height: vp.height });
    await page.waitForTimeout(150);
    await assertNoHorizontalOverflow(page, `${vp.width}x${vp.height}`);
    await page.screenshot({ path: path.join(SHOTS_DIR, `${vp.name}-viewport.png`) });
  }

  // Full mobile approval + worker failure journey at 390x844 and 360x800
  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(150);
  await assertNoHorizontalOverflow(page, "390x844 verified");
  await page.screenshot({ path: path.join(SHOTS_DIR, "14-clinical-390-viewport.png") });
  await page.screenshot({
    path: path.join(SHOTS_DIR, "14-clinical-390-full.png"),
    fullPage: true,
  });

  // Restart and complete a mobile approval flow that exhausts retries
  await restartDemo(page);
  await page.setViewportSize({ width: 360, height: 800 });
  await page.waitForTimeout(150);
  await assertNoHorizontalOverflow(page, "360x800 initial");
  await page.screenshot({ path: path.join(SHOTS_DIR, "15-clinical-360-viewport.png") });

  await page.getByRole("button", { name: "Compare notes" }).click();
  await expect(page.getByText("The notes disagree about a possible reaction.")).toBeVisible();
  await page.getByRole("button", { name: "Review what to share" }).click();
  await page.getByRole("button", { name: "Approve and share" }).click();
  await expect(page.getByText("Approved. Sending the summary to Pharmacy.")).toBeVisible();

  for (let n = 0; n < 5; n++) expect(runWorker(true)).toBe(1);
  await expect(page.getByText("We couldn’t confirm delivery.")).toBeVisible({ timeout: 10_000 });
  await expect(page.getByRole("heading", { name: "Shared with Pharmacy", exact: true })).toHaveCount(0);
  await assertNoHorizontalOverflow(page, "360x800 failed");
  await page.screenshot({
    path: path.join(SHOTS_DIR, "16-clinical-failed-360-full.png"),
    fullPage: true,
  });

  // Verify Pharmacy still sees History unresolved when delivery failed
  await page.getByRole("navigation", { name: "View demo as" }).getByRole("button", { name: "Pharmacy" }).click();
  await page.getByRole("button", { name: "Check shared history" }).click();
  await expect(page.getByRole("heading", { name: "History unresolved" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Review required" })).toHaveCount(0);
});
