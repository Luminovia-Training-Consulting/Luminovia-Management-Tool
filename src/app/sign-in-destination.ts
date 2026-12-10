/** Restore reviewed application links through sign-in without accepting arbitrary redirect URLs. */
import {
  clientRequestPath,
  parseClientRequestId,
} from "../features/commercial/client-request-link";
import { parseTextExamRevision } from "../lib/course-text-exam-link";

const uuid = "[0-9A-Fa-f]{8}(?:-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}";
const courseWorkspace = `/courses/${uuid}/workspace`;
const courseSections =
  "overview|schedule|participants|classes|instructors|materials|chat|enrolments|register|lesson-log|exam|exam-results|learning|submissions|evaluations|curriculum|gradebook|weighted-gradebook|portfolio|lti|readiness|statistics|closeout";

const exact = (route: string) => new RegExp(`^(?:${route})$`);
const shared = exact(
  `/notifications|${courseWorkspace}(?:#course-(?:${courseSections}))?|${courseWorkspace}\\?assignment=${uuid}#course-submissions`,
);
const portal = [
  exact(`${courseWorkspace}\\?question=${uuid}#course-learning`),
  exact(`/jobs/${uuid}(?:#job-briefing)?|/calendar`),
  exact(
    `/calendar\\?invitation=${uuid}#calendar-invitations|/calendar\\?assignment=${uuid}`,
  ),
  exact(`/client|/client\\?company=${uuid}#company-dispatch`),
  exact(`/finance(?:\\?invoice=${uuid}|#correction-${uuid})?`),
  exact(
    `/admin/finance\\?(?:reviewInvoice|reviewRequest|series)=${uuid}|/finance\\?series=${uuid}`,
  ),
  exact(
    `/(?:support|admin/platform/support|readiness|changes|enquiries|people)/${uuid}`,
  ),
  exact(
    `/chats\\?room=${uuid}(?:&message=${uuid})?|/(?:chats/)?forum\\?thread=${uuid}`,
  ),
  exact(
    `/announcements\\?revision=${uuid}|/delivery\\?session=${uuid}|/admin/assignments(?:\\?view=(?:appeals|jobs|training-import)|\\?create=job)?`,
  ),
  exact(
    `/enquiries|/changes|/admin/(?:operations|assignment-customer|deletions|finance/incoming|platform/lms)|/workbench(?:\\?(?:task|escalation)=${uuid})?`,
  ),
  exact(
    `/lms\\?view=classes(?:&company=${uuid})?(?:&class=${uuid}(?:#company-class-roster)?)?`,
  ),
  exact(
    `/lms\\?view=participants(?:&company=${uuid})?(?:&class=(?:${uuid}|unassigned))?(?:&action=invite)?`,
  ),
];
const academy = exact(
  "/administration(?:/(?:mail|audit))?|/timetable|/support/access|/analytics/learning|/settings|/api(?:/(?:docs|swagger))?",
);

const portalExam = exact(
  `${courseWorkspace}\\?textExamRevision=([0-9]+)#course-exam-results`,
);
const academyExam = exact(
  `${courseWorkspace}\\?textExamRevision=([0-9]+)#course-learning`,
);

function keepsTextExam(value: string, route: RegExp) {
  return parseTextExamRevision(route.exec(value)?.[1] ?? null) !== undefined;
}

function isPath(value: unknown): value is string {
  return typeof value === "string" && !/\s/.test(value);
}

export function portalSignInDestination(value: unknown): string | undefined {
  if (!isPath(value)) return;
  if (
    shared.test(value) ||
    keepsTextExam(value, portalExam) ||
    portal.some((route) => route.test(value))
  )
    return value;

  const request = "/client?request=";
  if (value.startsWith(request)) {
    const requestId = parseClientRequestId(value.slice(request.length));
    if (requestId && clientRequestPath(requestId) === value) return value;
  }
}

export function academySignInDestination(value: unknown): string | undefined {
  if (
    isPath(value) &&
    (shared.test(value) ||
      keepsTextExam(value, academyExam) ||
      academy.test(value))
  )
    return value;
}
