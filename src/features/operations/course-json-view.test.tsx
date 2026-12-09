/** The course overview download always uses the current actor and a redacted projection. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { CourseJsonViewButton } from "./course-json-view";

const app = vi.hoisted(() => ({
  checked: vi.fn(),
  rpc: vi.fn(),
  setHeader: vi.fn(),
  abortSignal: vi.fn(),
  download: vi.fn(),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "reader" } } }),
}));
vi.mock("../auth/mutation-session", () => ({
  checkedMutationSession: app.checked,
}));
vi.mock("./course-json-download", () => ({ downloadCourseJson: app.download }));
vi.mock("../../lib/online", () => ({ useOnline: () => true }));

const run = "a0000000-0000-4000-8000-000000000001";
const session = {
  starts_at: "2042-04-04T08:30:00Z",
  ends_at: "2042-04-04T11:00:00Z",
};
const view = {
  id: run,
  title: "Fictional course",
  description: "Course summary",
  syllabus: "Course subjects",
  time_zone: "Europe/Berlin",
  delivery_type: "onsite",
  ended: false,
  sessions: [session],
};

function showExport() {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <CourseJsonViewButton run={run} />
    </QueryClientProvider>,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Download course view as JSON" }),
  );
}

beforeEach(async () => {
  vi.resetAllMocks();
  await i18n.changeLanguage("en");
  app.checked.mockResolvedValue({
    client: { rpc: app.rpc },
    session: { access_token: "fictional-current-token" },
  });
  app.rpc.mockReturnValue({ setHeader: app.setHeader });
  app.setHeader.mockReturnValue({ abortSignal: app.abortSignal });
});
afterEach(cleanup);

it("keeps only shared course information from the new authorized workspace response", async () => {
  app.abortSignal.mockResolvedValue({
    error: null,
    data: {
      ...view,
      meeting_link: { url: "https://example.invalid/private" },
      contact: { phone: "12345" },
      roster: [{ name: "Fictional participant" }],
      quiz: { questions: ["Fictional protected exam"] },
      sessions: [{ ...session, attendance: "absent", private_entry: true }],
    },
  });
  showExport();
  await waitFor(() =>
    expect(app.download).toHaveBeenCalledWith(
      { format: "luminovia.course.view", version: 1, course: view },
      `luminovia-course-${run}.json`,
    ),
  );
  expect(app.rpc).toHaveBeenCalledWith("course_workspace", {
    p_run_id: run,
    p_projection: "browser_compact",
  });
  expect(app.setHeader).toHaveBeenCalledWith(
    "Authorization",
    "Bearer fictional-current-token",
  );
  expect(app.checked).toHaveBeenCalledTimes(2);
});

it("does not write a file after the account changes before download", async () => {
  app.abortSignal.mockResolvedValue({ data: view, error: null });
  app.checked
    .mockResolvedValueOnce({
      client: { rpc: app.rpc },
      session: { access_token: "fictional-current-token" },
    })
    .mockRejectedValueOnce(new Error("account_changed"));
  showExport();
  await screen.findByRole("alert");
  expect(app.download).not.toHaveBeenCalled();
});

it("exports an owned company template in the portable format without its budget", async () => {
  const companyId = "a0000000-0000-4000-8000-000000000002";
  const template = {
    title: view.title,
    description: view.description,
    syllabus: view.syllabus,
    prerequisites: "None",
  };
  const query = {
    select: vi.fn().mockReturnThis(),
    eq: vi.fn().mockReturnThis(),
    setHeader: vi.fn().mockReturnThis(),
    abortSignal: vi.fn().mockReturnThis(),
    single: vi.fn().mockResolvedValue({
      data: { ...template, planning_budget: { total_amount: 950 } },
      error: null,
    }),
  };
  const from = vi.fn().mockReturnValue(query);
  app.checked.mockResolvedValue({
    client: { rpc: app.rpc, from },
    session: { access_token: "fictional-current-token" },
  });
  app.abortSignal.mockResolvedValue({
    data: [{ id: companyId, name: "Fictional company" }],
    error: null,
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <CourseJsonViewButton templateId={run} organisationId={companyId} />
    </QueryClientProvider>,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Download course template as JSON" }),
  );
  await waitFor(() =>
    expect(app.download).toHaveBeenCalledWith(
      {
        format: "luminovia.course",
        version: 1,
        organisation_name: "Fictional company",
        course: template,
      },
      `luminovia-course-${run}.json`,
    ),
  );
  expect(query.eq.mock.calls).toEqual([
    ["id", run],
    ["owner_organisation_id", companyId],
  ]);
  expect(app.rpc).toHaveBeenCalledWith("client_organisations");
});
