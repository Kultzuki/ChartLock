import fs from "node:fs";
import path from "node:path";
import { expect, test, type Page } from "@playwright/test";

const SHOTS_DIR = path.resolve(__dirname, "../../../docs/phase-4");
const PRIVATE_MARKER_P101 = "PRIVATE-SYNTH-P101-MARKER-7429";
const PRIVATE_MARKER_P102 = "PRIVATE-SYNTH-P102-MARKER-9183";

async function assertNoHorizontalOverflow(page: Page, label: string) {
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth
  );
  expect(overflow, `Horizontal overflow detected at ${label}`).toBe(false);
}

test("Phase 4: Evidence quality states (E07/E08 contrast, stale/invalid, conflict, restricted), primary references, and responsive layouts", async ({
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

  // Open Decision Timeline (Clinical view) -> verify Phase 4 Evidence Quality & Clinical Reference Checks
  await page
    .getByRole("navigation", { name: "Primary sections" })
    .getByRole("button", { name: "Decision timeline" })
    .click();

  const evSection = page.getByRole("region", { name: "Evidence quality and reference checks" });
  await expect(evSection).toBeVisible({ timeout: 10_000 });
  await expect(evSection.getByText("DEMO-EGFR-FRESHNESS-180D (180d fixture policy)")).toBeVisible();

  // Verify E07 (strong document match 0.96 cannot supply missing lab) AND E08 (valid SQL lab survives weak text 0.21)
  const e07Card = evSection.locator("article", { hasText: "(E07)" });
  await expect(e07Card).toBeVisible();
  await expect(e07Card.getByText("Document score: 0.96")).toBeVisible();
  await expect(e07Card.getByText("Structured SQL lab: Absent")).toBeVisible();

  const e08Card = evSection.locator("article", { hasText: "(E08)" });
  await expect(e08Card).toBeVisible();
  await expect(e08Card.getByText("Document score: 0.21")).toBeVisible();
  await expect(e08Card.getByText("Structured SQL lab: Present")).toBeVisible();

  // Verify Stale, Invalid, Conflict, Source Unavailable, and Access Restricted cards
  await expect(evSection.getByText("STALE", { exact: true })).toBeVisible();
  await expect(evSection.getByText("INVALID_EVIDENCE", { exact: true })).toBeVisible();
  await expect(evSection.getByText("DISCREPANCY", { exact: true }).first()).toBeVisible();
  await expect(evSection.getByText("SOURCE_UNAVAILABLE", { exact: true })).toBeVisible();
  await expect(evSection.getByText("ACCESS_RESTRICTED", { exact: true })).toBeVisible();

  // Expand reviewed primary references & hashes
  await evSection.getByText(/Reviewed primary references & hashes \(4\)/i).click();
  await expect(evSection.getByText("REF-FDA-METFORMIN-EGFR", { exact: false })).toBeVisible();
  await expect(evSection.getByText("REF-DAILYMED-IBUPROFEN", { exact: false })).toBeVisible();
  await expect(evSection.getByText("REF-DAILYMED-AMOX-CLAV", { exact: false })).toBeVisible();

  // Capture clean full-page screenshots at 1440, 1024, and 390 (scroll to top so sticky header never slices cards)
  await assertNoHorizontalOverflow(page, "1440 Phase 4 Clinical Evidence Quality");
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForTimeout(80);
  await page.screenshot({ path: path.join(SHOTS_DIR, "p4-01-evidence-quality-clinical-1440.png"), fullPage: true });

  // Interactive filter tab test: Retrieval vs SQL (E07/E08)
  const filterTabs = evSection.getByRole("tablist", { name: "Filter evidence quality states" });
  await filterTabs.getByRole("tab", { name: "Retrieval vs SQL (E07/E08)" }).click();
  await expect(evSection.getByText("Strong document match cannot supply missing lab (E07)")).toBeVisible();
  await expect(evSection.getByText("Valid structured result survives weak text match (E08)")).toBeVisible();
  await expect(evSection.getByText("STALE", { exact: true })).toHaveCount(0);
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForTimeout(80);
  await page.screenshot({ path: path.join(SHOTS_DIR, "p4-02-e07-e08-contrast-1440.png"), fullPage: true });

  // Reset filter to All states for tablet & mobile layout checks
  await filterTabs.getByRole("tab", { name: "All states" }).click();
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
  await expect(evSection.getByText("ACCESS_RESTRICTED")).toBeVisible();
  await expect(evSection.getByText("Document score: 0.96")).toHaveCount(0);
  await expect(evSection.getByText(/Reviewed primary references/i)).toHaveCount(0);
  const billingHtml = await page.content();
  expect(billingHtml).not.toContain(PRIVATE_MARKER_P101);
  expect(billingHtml).not.toContain(PRIVATE_MARKER_P102);
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.waitForTimeout(80);
  await page.screenshot({ path: path.join(SHOTS_DIR, "p4-05-evidence-quality-billing-1440.png"), fullPage: true });
});
