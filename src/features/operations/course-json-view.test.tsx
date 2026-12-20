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
  nativeRpc: vi.fn(),
  setHeader: vi.fn(),
  abortSignal: vi.fn(),
  download: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: app.nativeRpc }) }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "reader" } } }),
}));
vi.mock("../auth/mutation-session", () => ({
  checkedMutationSession: app.checked,
}));
vi.mock("./course-json-save", () => ({ downloadCourseJson: app.download }));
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
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("Your session could not be verified");
  expect(alert).toHaveTextContent("JSON_ACCOUNT_CHANGED");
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
  const from = vi.fn();
  app.checked.mockResolvedValue({
    client: { rpc: app.rpc, from },
    session: { access_token: "fictional-current-token" },
  });
  const response = Promise.resolve({
    data: {
      format: "luminovia.course",
      version: 1,
      organisation_name: "Fictional company",
      course: { ...template, topics: [topic] },
    },
    error: null,
  });
  app.nativeRpc.mockReturnValue(
    Object.assign(response, {
      setHeader: app.setHeader,
      abortSignal: app.abortSignal,
    }),
  );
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
  expect(app.nativeRpc).toHaveBeenCalledWith("course_library", {
    p_lookup: "export",
    company: companyId,
    template: run,
  });
  expect(app.setHeader).toHaveBeenCalledWith(
    "Authorization",
    "Bearer fictional-current-token",
  );
  expect(from).not.toHaveBeenCalled();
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
  const from = vi.fn();
  app.checked.mockResolvedValue({
    client: { rpc: app.rpc, from },
    session: { access_token: "fictional-current-token" },
  });
  const response = Promise.resolve({
    data: {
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
    },
    error: null,
  });
  app.nativeRpc.mockReturnValue(
    Object.assign(response, {
      setHeader: app.setHeader,
      abortSignal: app.abortSignal,
    }),
  );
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
  expect(app.nativeRpc).toHaveBeenCalledWith("course_library", {
    p_lookup: "export",
    company: companyId,
    run,
  });
  expect(from).not.toHaveBeenCalled();
});

it("refuses a company package before reading the course when current membership is missing", async () => {
  const from = vi.fn();
  app.checked.mockResolvedValue({
    client: { rpc: app.rpc, from },
    session: { access_token: "fictional-current-token" },
  });
  const response = Promise.resolve({
    data: null,
    error: {
      code: "42501",
      message: "Bearer forbidden",
      request_id: "private-user",
    },
  });
  app.nativeRpc.mockReturnValue(
    Object.assign(response, {
      setHeader: app.setHeader,
      abortSignal: app.abortSignal,
    }),
  );
  const select = renderExport({ run, organisationId: companyId });
  fireEvent.click(
    screen.getByRole("button", { name: "Export course for import" }),
  );
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("The server denied the export");
  expect(alert).toHaveTextContent("42501");
  expect(alert).not.toHaveTextContent(/import|sign in|Bearer|private-user/);
  expect(from).not.toHaveBeenCalled();
  expect(app.download).not.toHaveBeenCalled();
  expect(
    screen.getByRole("link", { name: "Report an export issue" }),
  ).toHaveAttribute("href", "/support?new=1");

  select({ run: nextRun, organisationId: companyId });
  expect(screen.queryByRole("alert")).toBeNull();
});

it("keeps the next company course export available while an abandoned export finishes", async () => {
  const pkg = {
    data: {
      format: "luminovia.course",
      version: 1,
      organisation_name: "Fictional company",
      course: {
        title: view.title,
        description: view.description,
        syllabus: view.syllabus,
        prerequisites: "None",
        exam_required: true,
        topics: [],
      },
      run: {
        time_zone: view.time_zone,
        delivery_type: view.delivery_type,
        teaching_language: "de",
        sessions: [session],
      },
    },
    error: null,
  };
  const from = vi.fn();
  app.checked.mockResolvedValue({
    client: { rpc: app.rpc, from },
    session: { access_token: "fictional-current-token" },
  });
  let finish!: (result: typeof pkg) => void;
  const pending = new Promise<typeof pkg>((resolve) => {
    finish = resolve;
  });
  app.nativeRpc.mockReturnValueOnce(
    Object.assign(pending, {
      setHeader: app.setHeader,
      abortSignal: app.abortSignal,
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
    finish(pkg);
  });
  expect(screen.queryByRole("alert")).toBeNull();
  expect(from).not.toHaveBeenCalled();
  expect(app.download).not.toHaveBeenCalled();
});
