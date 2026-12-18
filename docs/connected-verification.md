# Connected demo verification · 18 December 2026

This release uses synthetic patients, one owner-controlled Meko account and a local PostgreSQL 16 database. The connected app runs on loopback. Its runtime mode is named `integration` because the presentation password is available only in that configuration. The three role sessions are separate. Anyone with the shared password can start any of them.

## Observed with real services

- The inventory showed nine visible packs. Detailed checks verified all eight configured bindings, owner grants and both shared-care conversation search opt-outs. The inventory listing alone did not reliably show the opt-out. No new pack was created.
- A previously approved P-101 v1 delivery had exhausted five attempts. The worker recovered it from the collective list with the saved remote ID and matching approved digest. Two promoted rows had the same text. Only the stored ID matched this publication. Recovery made no additional memory add or promotion.
- From a new Pharmacy session, a real reconciliation used three Meko requests and returned HTTP 200, version 1 and `review_required`. The clinical handoff was saved in its own pack. Artifact read-back and decision replay both returned HTTP 200 and verified integrity.
- Billing retrieved the assigned claim. Its blocked clinical request caused no increase in recorded Meko or Nebius attempts. The three roles could switch between their assigned P-101 and P-102 records. A second tab returned to sign-in after logout.
- One Nebius summary for each of Doctor, Pharmacy and Billing returned HTTP 200 with three, two and two cited entries respectively. These individual checks do not establish benchmark quality or latency.
- The timeline retained the same publication timestamp on repeated reads. Conversation references are shown separately from native Meko Observe verification.

## Release changes and affected cases

The promoted-list response supplied an ID, text and promotion timestamp but omitted the original metadata. Direct lookup of the promoted ID did not return a private record. For L02, L04, L05 and G08, the worker and Pharmacy can now bind such a collective result using the reviewed destination, stored remote ID, exact canonical text, digest, patient, version and approved publication. If metadata is present it must agree. A content match alone cannot authorize consumption. The recovery command only checks existing deliveries with saved IDs. It cannot create or promote another copy.

For L07 and L08 the workspace requires another check after the active publication changes, including when the only older decision was an unresolved baseline. Pending corrections block prior results immediately. For G02, G06, G07 and G13 the browser clears old role state across tabs. Real provider attempt counters cover the connected API and worker from this release forward. They are local measurements, exclude standalone diagnostics and do not reconstruct older usage.

## Limits

The presentation installation intentionally retains the verified v1 warning and handoff. The end-to-end correction, including direct and indirect invalidation, v2 publication and replay, ran with synthetic fixtures and local HTTP provider doubles. This release did not repeat the original cloud add, promotion or withdrawal. Native Observe correlation remains unverified. G17 and G18 require independent provider principals and remain outside the single-account demonstration. The connected evaluation CLI is preflight-only.

The Phase 6 recording uses an earlier interface. Some scenes include a test role switcher. The current app signs out before switching roles. The closing figures refer to 48 applicable offline cases, including 17 measured exposure checks. No unauthorized exposure was observed in that sample. The recording is a walkthrough, not an uninterrupted capture of the connected verification above.
