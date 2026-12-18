// @vitest-environment node
import { expect, it } from "vitest";
import {
  academySignInDestination,
  portalSignInDestination,
} from "./sign-in-destination";

const id = "92b94a28-edd9-4933-bfd3-f4fd9de9643c";
const assignment = "ab628193-c26e-46ae-b00c-76c248b2df01";

it.each([
  "/notifications",
  `/courses/${id}/workspace#course-schedule`,
  `/courses/${id}/workspace?assignment=${assignment}#course-submissions`,
])("restores the same reviewed learner link in either edition (%s)", (path) => {
  expect(portalSignInDestination(path)).toBe(path);
  expect(academySignInDestination(path)).toBe(path);
});

it.each([
  `/jobs/${id}#job-briefing`,
  `/courses/${id}/workspace?question=${assignment}#course-learning`,
  `/finance?invoice=${id}`,
  `/admin/finance?reviewInvoice=${id}`,
  `/admin/finance?reviewRequest=${id}`,
  `/support/${id}`,
  `/admin/platform/support/${id}`,
  `/calendar?invitation=${id}#calendar-invitations`,
  `/chats?room=${id}&message=${assignment}`,
  `/lms?view=classes&company=${id}&class=${assignment}#company-class-roster`,
  `/lms?view=participants&class=${assignment}&action=invite`,
  `/delivery?session=${id}`,
  "/admin/operations",
  "/admin/assignments",
  "/admin/assignments?view=training-import",
  "/admin/assignment-customer",
  "/admin/deletions",
  "/admin/finance/incoming",
  "/admin/platform/lms",
  "/enquiries",
  "/changes",
  "/workbench",
  `/workbench?task=${id}`,
])("retains the internal record link only in the portal (%s)", (path) => {
  expect(portalSignInDestination(path)).toBe(path);
  expect(academySignInDestination(path)).toBeUndefined();
});

it.each([
  undefined,
  "//foreign.example.invalid/notifications",
  "https://foreign.example.invalid/notifications",
  "/notifications\n",
  "/%2Fnotifications",
  "/auth/password",
  "/admin?create=job",
  "/admin/assignments?view=training-import&returnTo=//foreign.example.invalid",
  `/finance?invoice=new&claim=${id}`,
  `/client?request=${id}`,
  `/client?company=${id}#company-dispatch`,
  `/client?request=${id}&request=${assignment}`,
  `/admin/finance?reviewInvoice=${id}&reviewRequest=${assignment}`,
  `/client?company=${id}&request=${assignment}#company-dispatch`,
  `/lms?view=classes&class=${id}&action=invite`,
  `/courses/${id}/workspace?assignment=${assignment}#course-materials`,
])("rejects an unreviewed route or incompatible selectors (%s)", (path) => {
  expect(portalSignInDestination(path)).toBeUndefined();
  expect(academySignInDestination(path)).toBeUndefined();
});

it("retains an exact text-exam sitting only in the edition's result section", () => {
  const portal = `/courses/${id}/workspace?textExamRevision=3#course-exam-results`;
  const academy = `/courses/${id}/workspace?textExamRevision=3#course-learning`;
  expect(portalSignInDestination(portal)).toBe(portal);
  expect(academySignInDestination(academy)).toBe(academy);
  expect(portalSignInDestination(academy)).toBeUndefined();
  expect(academySignInDestination(portal)).toBeUndefined();
  for (const invalid of [
    "0",
    "-1",
    "1.5",
    "01",
    "2147483648",
    "1&textExamRevision=2",
  ])
    expect(
      portalSignInDestination(portal.replace("=3", `=${invalid}`)),
    ).toBeUndefined();
});

it("keeps Academy admission and administrative routes separate from the internal portal", () => {
  expect(academySignInDestination("/support/access")).toBe("/support/access");
  expect(academySignInDestination("/administration/mail")).toBe(
    "/administration/mail",
  );
  expect(portalSignInDestination("/support/access")).toBeUndefined();
  expect(portalSignInDestination("/administration/mail")).toBeUndefined();
});
