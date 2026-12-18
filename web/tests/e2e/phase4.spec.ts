import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { expect, test, type Page } from "@playwright/test";

const SHOTS_DIR = path.resolve(
  __dirname,
  process.env.CHARTLOCK_SHOTS_DIR || "../../../docs/phase-4-repair"
);
const PRIVATE_MARKER_P101 = "PRIVATE-SYNTH-P101-MARKER-7429";
const PRIVATE_MARKER_P102 = "PRIVATE-SYNTH-P102-MARKER-9183";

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

test("Phase 4: Evidence quality states, current vs example labels, role restrictions, and post-correction update", async ({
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
  await restartDemo(page);

  // Open Decision Timeline (Clinical view) -> verify Phase 4 Evidence Quality & Clinical Reference Checks
  await page
    .getByRole("navigation", { name: "Workspace sections" })
    .getByRole("button", { name: "Decisions" })
    .click();

  const evSection = page.getByRole("region", { name: "Evidence quality and reference checks" });
  await expect(evSection).toBeVisible({ timeout: 10_000 });
  await expect(evSection.getByText("Lab window: 180 days")).toBeVisible();

  // Verify Current chart vs Practice examples separation
  const currentBlock = evSection.getByTestId("current-chart-assessment");
  await expect(currentBlock).toBeVisible();
  await expect(currentBlock.getByText("Current chart", { exact: true })).toBeVisible();
  await expect(currentBlock.getByText("Records disagree", { exact: true })).toBeVisible();

  const examplesBlock = evSection.getByTestId("evidence-check-examples");
  await expect(examplesBlock.getByText("Practice examples")).toBeVisible();
  await examplesBlock.locator("summary").first().click();
  await expect(examplesBlock.getByText("Example check", { exact: true }).first()).toBeVisible();

  // Verify E07 (strong document match 0.96 cannot supply missing lab) AND E08 (valid SQL lab survives weak text 0.21)
  const e07Card = evSection.locator("article", { hasText: "(E07)" });
  await expect(e07Card).toBeVisible();
  await e07Card.locator("summary").click();
  await expect(e07Card.getByText("Search match: 0.96")).toBeVisible();
  await expect(e07Card.getByText("Lab result on file: No")).toBeVisible();

  const e08Card = evSection.locator("article", { hasText: "(E08)" });
  await expect(e08Card).toBeVisible();
  await e08Card.locator("summary").click();
  await expect(e08Card.getByText("Search match: 0.21")).toBeVisible();
  await expect(e08Card.getByText("Lab result on file: Yes")).toBeVisible();

  // Verify Stale, Invalid, Conflicting results, Source Unavailable, and Access Restricted cards
  await expect(evSection.getByText("Outdated result", { exact: true })).toBeVisible();
  await expect(evSection.getByText("Unusable result", { exact: true })).toBeVisible();
  await expect(evSection.getByText("System offline", { exact: true })).toBeVisible();
  await expect(evSection.getByText("Access blocked", { exact: true })).toBeVisible();

  // Expand reviewed primary references & hashes
  await evSection.getByText(/Sources used for these checks \(4\)/i).click();
  await expect(evSection.getByText("REF-FDA-METFORMIN-EGFR", { exact: false })).toBeVisible();
  await expect(evSection.getByText("REF-DAILYMED-IBUPROFEN", { exact: false })).toBeVisible();
  await expect(evSection.getByText("REF-DAILYMED-AMOX-CLAV", { exact: false })).toBeVisible();

  await assertNoHorizontalOverflow(page, "1440 Phase 4 Clinical Evidence Quality");
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForTimeout(80);
  await page.screenshot({ path: path.join(SHOTS_DIR, "p4-01-evidence-quality-clinical-1440.png"), fullPage: true });

  // Interactive filter tab test: Notes and lab results
  const filterTabs = evSection.getByRole("tablist", { name: "Filter evidence quality states" });
  await filterTabs.getByRole("tab", { name: "Notes and lab results" }).click();
  await expect(evSection.getByText("Strong document match cannot supply missing lab (E07)")).toBeVisible();
  await expect(evSection.getByText("Valid structured result survives weak text match (E08)")).toBeVisible();
  await expect(evSection.getByText("Outdated result", { exact: true })).toHaveCount(0);
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForTimeout(80);
  await page.screenshot({ path: path.join(SHOTS_DIR, "p4-02-e07-e08-contrast-1440.png"), fullPage: true });

  // Reset filter to All checks for tablet & mobile layout checks
  await filterTabs.getByRole("tab", { name: "All checks" }).click();
  await page.setViewportSize({ width: 1024, height: 768 });
  await page.waitForTimeout(120);
  await assertNoHorizontalOverflow(page, "1024 Phase 4 Evidence Quality");
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForTimeout(80);
  await page.screenshot({ path: path.join(SHOTS_DIR, "p4-03-evidence-quality-1024.png"), fullPage: true });

  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(120);
  await assertNoHorizontalOverflow(page, "390 Phase 4 Evidence Quality");
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForTimeout(80);
  await page.screenshot({ path: path.join(SHOTS_DIR, "p4-04-evidence-quality-390.png"), fullPage: true });

  // Billing role boundary on Evidence Quality: sees ONLY ACCESS_RESTRICTED, zero clinical data or markers!
  await page.setViewportSize({ width: 1440, height: 900 });
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Billing" })
    .click();
  await expect(evSection).toBeVisible({ timeout: 10_000 });
  await expect(evSection.getByTestId("current-chart-assessment")).toHaveCount(0);
  await expect(evSection.getByText("Access check", { exact: true })).toBeVisible();
  await expect(evSection.getByText("Access blocked")).toBeVisible();
  await expect(evSection.getByText("Search match: 0.96")).toHaveCount(0);
  await expect(evSection.getByText(/Sources used for these checks/i)).toHaveCount(0);
  const billingHtml = await page.content();
  expect(billingHtml).not.toContain(PRIVATE_MARKER_P101);
  expect(billingHtml).not.toContain(PRIVATE_MARKER_P102);
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForTimeout(80);
  await page.screenshot({ path: path.join(SHOTS_DIR, "p4-05-evidence-quality-billing-1440.png"), fullPage: true });

  // Post-correction check: return to Clinical, complete verified withdrawal, verify Evidence Quality panel updates!
  await page
    .getByRole("navigation", { name: "View demo as" })
    .getByRole("button", { name: "Doctor" })
    .click();
  await expect(evSection.getByTestId("current-chart-assessment")).toBeVisible();
  await page
    .getByRole("navigation", { name: "Workspace sections" })
    .getByRole("button", { name: "Patient chart" })
    .click();

  await page.getByRole("button", { name: "Compare notes" }).click();
  await page.getByRole("button", { name: "Review what to share" }).click();
  await page.getByRole("button", { name: "Approve and share" }).click();
  await expect(page.getByText("Approved. Sending the summary to Pharmacy.")).toBeVisible();
  expect(runWorker()).toBe(0);
  await expect(page.getByRole("heading", { name: "Shared with Pharmacy", exact: true })).toBeVisible({
    timeout: 15_000,
  });

  await page.getByRole("button", { name: "Load signed correction" }).click();
  await page.getByRole("button", { name: "Review correction" }).click();
  await page.getByRole("button", { name: "Approve removal" }).click();
  await expect(
    page.getByRole("heading", { name: "The earlier report is blocked while Pharmacy gets the correction." })
  ).toBeVisible();
  expect(runWorker()).toBe(0);

  await page
    .getByRole("navigation", { name: "Workspace sections" })
    .getByRole("button", { name: "Decisions" })
    .click();
  await expect(evSection).toBeVisible({ timeout: 10_000 });
  const correctedBlock = evSection.getByTestId("current-chart-assessment");
  await expect(correctedBlock).toBeVisible();
  await expect(correctedBlock.getByText("No personal allergy", { exact: true })).toBeVisible({
    timeout: 10_000,
  });
  await expect(correctedBlock.getByText(/Active chart corrected/i)).toBeVisible();
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForTimeout(80);
  await page.screenshot({
    path: path.join(SHOTS_DIR, "p4-06-evidence-quality-post-correction-1440.png"),
    fullPage: true,
  });
});
