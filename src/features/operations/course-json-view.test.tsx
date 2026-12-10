/** The course overview download always uses the current actor and a redacted projection. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import {
  companyCourseJsonRejection,
  readCourseJsonPackage,
} from "./course-json-package";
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
const companyId = "a0000000-0000-4000-8000-000000000002";
const nextRun = "a0000000-0000-4000-8000-000000000003";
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

/** Use the same routing context as the support recovery link in the portal. */
function renderExport(target: Parameters<typeof CourseJsonViewButton>[0]) {
  const client = new QueryClient();
  const inPortal = (selected: typeof target) => (
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <CourseJsonViewButton {...selected} />
      </MemoryRouter>
    </QueryClientProvider>
  );
  const { rerender } = render(inPortal(target));
  return (selected: typeof target) => rerender(inPortal(selected));
}

/** Start a shared view export without selecting the owned company projection. */
function showExport() {
  renderExport({ run });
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

it("keeps exam planning and portable topic labels in the owned template export", async () => {
  const topic = {
    kind: "topic",
    label_de: "Fiktives Thema",
    label_en: "Fictional topic",
  };
  const template = {
    title: view.title,
    description: view.description,
    syllabus: view.syllabus,
    prerequisites: "None",
    exam_required: true,
  };
  const query = {
    select: vi.fn().mockReturnThis(),
    eq: vi.fn().mockReturnThis(),
    limit: vi.fn().mockReturnThis(),
    setHeader: vi.fn().mockReturnThis(),
    abortSignal: vi.fn().mockReturnThis(),
    single: vi.fn().mockResolvedValue({
      data: {
        ...template,
        course_template_topics: [
          {
            topics: { ...topic, id: "source-topic", aliases: ["source alias"] },
          },
        ],
        planning_budget: { total_amount: 950 },
      },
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
  renderExport({ templateId: run, organisationId: companyId });
  fireEvent.click(
    screen.getByRole("button", { name: "Download course template as JSON" }),
  );
  await waitFor(() =>
    expect(app.download).toHaveBeenCalledWith(
      {
        format: "luminovia.course",
        version: 1,
        organisation_name: "Fictional company",
        course: { ...template, topics: [topic] },
      },
      `luminovia-course-${run}.json`,
    ),
  );
  expect(query.eq.mock.calls).toEqual([
    ["id", run],
    ["owner_organisation_id", companyId],
  ]);
  expect(app.rpc).toHaveBeenCalledWith("client_organisations");
  expect(query.select).toHaveBeenCalledWith(
    "title,description,syllabus,prerequisites,exam_required,course_template_topics(topics(kind,label_de,label_en))",
  );
  expect(query.limit).toHaveBeenCalledWith(51, {
    referencedTable: "course_template_topics",
  });
});

it("exports the owned schedule as a package the company import reader can reopen", async () => {
  const topic = {
    kind: "tool",
    label_de: "Fiktives Werkzeug",
    label_en: "Fictional tool",
  };
  const course = {
    title: view.title,
    description: view.description,
    syllabus: view.syllabus,
    prerequisites: "None",
    exam_required: true,
  };
  const query = {
    select: vi.fn().mockReturnThis(),
    eq: vi.fn().mockReturnThis(),
    order: vi.fn().mockReturnThis(),
    limit: vi.fn().mockReturnThis(),
    setHeader: vi.fn().mockReturnThis(),
    abortSignal: vi.fn().mockReturnThis(),
    single: vi.fn().mockResolvedValue({
      data: {
        id: run,
        organisation_id: companyId,
        time_zone: view.time_zone,
        delivery_type: view.delivery_type,
        teaching_language: "de",
        venue: "https://example.invalid/private",
        course_templates: {
          ...course,
          course_template_topics: [
            { topics: { ...topic, id: "source-topic" } },
          ],
          private_file_id: "private",
        },
        course_sessions: [{ ...session, attendance: "present" }],
        customers: [{ other_company: true }],
      },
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
  renderExport({ run, organisationId: companyId });
  fireEvent.click(
    screen.getByRole("button", { name: "Export course for import" }),
  );
  await waitFor(() => expect(app.download).toHaveBeenCalledOnce());
  const [[document, filename]] = app.download.mock.calls;
  const serialized = JSON.stringify(document);
  const file = new File([serialized], filename);
  Object.defineProperty(file, "text", { value: async () => serialized });
  const reopened = await readCourseJsonPackage(file);
  expect(reopened).toEqual({
    format: "luminovia.course",
    version: 1,
    organisation_name: "Fictional company",
    course: { ...course, topics: [topic] },
    run: {
      time_zone: view.time_zone,
      delivery_type: view.delivery_type,
      teaching_language: "de",
      sessions: [session],
    },
  });
  expect(companyCourseJsonRejection(reopened)).toBeUndefined();
  expect(from).toHaveBeenCalledWith("course_runs");
  expect(query.eq.mock.calls).toEqual([
    ["id", run],
    ["organisation_id", companyId],
  ]);
  expect(query.limit).toHaveBeenCalledWith(61, {
    referencedTable: "course_sessions",
  });
  expect(query.limit).toHaveBeenCalledWith(51, {
    referencedTable: "course_templates.course_template_topics",
  });
});

it("refuses a company package before reading the course when current membership is missing", async () => {
  const from = vi.fn();
  app.checked.mockResolvedValue({
    client: { rpc: app.rpc, from },
    session: { access_token: "fictional-current-token" },
  });
  app.abortSignal.mockResolvedValue({ data: [], error: null });
  const select = renderExport({ run, organisationId: companyId });
  fireEvent.click(
    screen.getByRole("button", { name: "Export course for import" }),
  );
  await screen.findByRole("alert");
  expect(from).not.toHaveBeenCalled();
  expect(app.download).not.toHaveBeenCalled();
  expect(
    screen.getByRole("link", { name: "Report an export issue" }),
  ).toHaveAttribute("href", "/support?new=1");

  select({ run: nextRun, organisationId: companyId });
  expect(screen.queryByRole("alert")).toBeNull();
});

it("keeps the next company course export available while an abandoned export finishes", async () => {
  const directory = {
    data: [{ id: companyId, name: "Fictional company" }],
    error: null,
  };
  const from = vi.fn();
  app.checked.mockResolvedValue({
    client: { rpc: app.rpc, from },
    session: { access_token: "fictional-current-token" },
  });
  let finish!: (result: typeof directory) => void;
  app.abortSignal.mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve;
    }),
  );
  const select = renderExport({ run, organisationId: companyId });
  fireEvent.click(
    screen.getByRole("button", { name: "Export course for import" }),
  );
  await waitFor(() => expect(app.abortSignal).toHaveBeenCalledOnce());

  select({ run: nextRun, organisationId: companyId });
  const [[signal]] = app.abortSignal.mock.calls;
  expect(signal.aborted).toBe(true);
  expect(
    screen.getByRole("button", { name: "Export course for import" }),
  ).toBeEnabled();

  await act(async () => {
    finish(directory);
  });
  expect(screen.queryByRole("alert")).toBeNull();
  expect(from).not.toHaveBeenCalled();
  expect(app.download).not.toHaveBeenCalled();
});
