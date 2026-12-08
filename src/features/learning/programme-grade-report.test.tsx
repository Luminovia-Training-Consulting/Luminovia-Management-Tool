/** Verify released grade exports against fictional session changes and view disposal. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { ProgrammeGradeReport } from "./programme-grade-report";
import "./learning-program-i18n";

const fixture = vi.hoisted(() => ({
  read: vi.fn(),
  getSession: vi.fn(),
  download: vi.fn(),
  workspaceSession: undefined as
    { user: { id: string }; access_token: string } | undefined,
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: () => ({ abortSignal: fixture.read }),
    auth: { getSession: fixture.getSession },
  }),
}));
vi.mock("../../lib/csv", () => ({ downloadCsv: fixture.download }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: fixture.workspaceSession }),
}));

const actor = "7889e175-5ee5-44bc-87af-158a7f594305";
const programme = "802219fe-357e-4580-bb67-c4159451cb87";
const nativeSession = "6a4928e7-30e2-490a-baf6-a344957fc36b";
const learner = {
  id: "c07c53ca-88d7-4609-ac99-d8413c200667",
  name: "Fictional learner",
};
const releasedAt = "2026-03-05T10:00:00Z";
const grade = {
  position: 1,
  course_id: "66ceb25d-df35-4f66-9c4c-e4ea4ae07b9c",
  title: "Fictional course",
  revision: 1,
  policy_version: 1,
  released_at: releasedAt,
  percent: 84,
  passed: true,
};

/** Reproduce the local identity comparison with a token containing fictional claims. */
function session(userId: string, sessionId: string) {
  return {
    user: { id: userId },
    access_token: `header.${btoa(JSON.stringify({ session_id: sessionId, aal: "aal1" }))}.signature`,
  };
}

/** The initial view and the later refresh can return different authorised grades. */
function page(kind: "cohort" | "learner", percent = grade.percent) {
  const report = {
    grade_count: 1,
    mean_percent: percent,
    grades: [{ ...grade, percent }],
  };
  return {
    error: null,
    data:
      kind === "cohort"
        ? {
            rows: [{ name: learner.name, participant_id: learner.id, report }],
            more: false,
          }
        : report,
  };
}

/** Hold an authorised response while the fixture changes the active session. */
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((settle) => {
    resolve = settle;
  });
  return { promise, resolve };
}

/** Open the native details element and select the fictional learner when needed. */
async function openReport(kind: "cohort" | "learner") {
  fixture.read.mockResolvedValueOnce(page(kind));
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ProgrammeGradeReport
          actor={actor}
          program={programme}
          learners={[learner]}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  const disclosure = screen
    .getByText(
      kind === "cohort" ? "Cohort course grades" : "Released programme grades",
    )
    .closest("details")!;
  disclosure.open = true;
  fireEvent(disclosure, new Event("toggle"));
  if (kind === "learner")
    await userEvent.selectOptions(
      screen.getByRole("combobox", { name: "Learner for grade report" }),
      learner.id,
    );
  const button = await screen.findByRole("button", {
    name:
      kind === "cohort"
        ? "Export grades on this page as CSV"
        : "Download grade report as CSV",
  });
  return { button, disclosure, client };
}

beforeEach(async () => {
  vi.resetAllMocks();
  fixture.workspaceSession = session(actor, nativeSession);
  fixture.getSession.mockResolvedValue({
    error: null,
    data: { session: fixture.workspaceSession },
  });
  await i18n.changeLanguage("en");
});
afterEach(cleanup);

it("downloads the freshly authorised cohort page in the active session", async () => {
  const { button } = await openReport("cohort");
  fixture.read.mockResolvedValueOnce(page("cohort", 91));
  await userEvent.click(button);
  await waitFor(() => expect(fixture.download).toHaveBeenCalledTimes(1));
  expect(fixture.download.mock.calls[0][1].at(-1)).toEqual([
    learner.name,
    learner.id,
    grade.title,
    91,
    grade.passed,
    grade.released_at,
  ]);
});

it("blocks exports when the native session cannot be identified", async () => {
  fixture.workspaceSession = {
    user: { id: actor },
    access_token: "fixture-without-session-claims",
  };
  fixture.getSession.mockResolvedValue({
    error: null,
    data: { session: fixture.workspaceSession },
  });
  const { button } = await openReport("cohort");
  await userEvent.click(button);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "The current grade report could not be downloaded.",
  );
  expect(fixture.read).toHaveBeenCalledTimes(1);
  expect(fixture.download).not.toHaveBeenCalled();
});

it.each([
  {
    kind: "cohort" as const,
    next: session("e481aa25-dc58-46cb-b8ab-c43bf6bf4079", nativeSession),
  },
  {
    kind: "learner" as const,
    next: session(actor, "6131c38f-385b-4980-8bbc-708f69d3025a"),
  },
])(
  "blocks late $kind results after a native session change",
  async ({ kind, next }) => {
    const { button } = await openReport(kind);
    const response = deferred<ReturnType<typeof page>>();
    fixture.read.mockReturnValueOnce(response.promise);
    await userEvent.click(button);
    await waitFor(() => expect(fixture.read).toHaveBeenCalledTimes(2));
    // Supabase's session storage can update before the old workspace unmounts.
    fixture.getSession.mockResolvedValue({
      error: null,
      data: { session: next },
    });
    await act(async () => response.resolve(page(kind)));
    await waitFor(() => expect(button).toBeEnabled());
    expect(fixture.download).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "The current grade report could not be downloaded.",
    );
  },
);

it("discards a cohort download when its report closes during the final session check", async () => {
  const { button, disclosure, client } = await openReport("cohort");
  const sessionCheck = deferred<{
    data: { session: typeof fixture.workspaceSession };
    error: null;
  }>();
  fixture.read.mockResolvedValueOnce(page("cohort"));
  fixture.getSession
    .mockResolvedValueOnce({
      error: null,
      data: { session: fixture.workspaceSession },
    })
    .mockReturnValueOnce(sessionCheck.promise);
  await userEvent.click(button);
  await waitFor(() => expect(fixture.getSession).toHaveBeenCalledTimes(2));
  disclosure.open = false;
  fireEvent(disclosure, new Event("toggle"));
  await act(async () =>
    sessionCheck.resolve({
      error: null,
      data: { session: fixture.workspaceSession },
    }),
  );
  await waitFor(() =>
    expect(client.getMutationCache().getAll()).toHaveLength(0),
  );
  expect(fixture.download).not.toHaveBeenCalled();
});
