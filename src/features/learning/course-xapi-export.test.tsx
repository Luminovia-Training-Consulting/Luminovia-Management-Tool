/** Verify fictional xAPI exports are only delivered by the active course view. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { CourseXapiExport } from "./course-xapi-export";

const fixture = vi.hoisted(() => ({
  rpc: vi.fn(),
  getSession: vi.fn(),
  saveBlob: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc: fixture.rpc, auth: { getSession: fixture.getSession } }),
}));
vi.mock("../../lib/blob-download", () => ({ saveBlob: fixture.saveBlob }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session }),
}));

const actor = "7889e175-5ee5-44bc-87af-158a7f594305";
const run = "802219fe-357e-4580-bb67-c4159451cb87";
const claims = {
  session_id: "6a4928e7-30e2-490a-baf6-a344957fc36b",
  aal: "aal1",
};
const session = {
  user: { id: actor },
  access_token: `header.${btoa(JSON.stringify(claims))}.fixture`,
};
const reply = {
  error: null,
  data: {
    profile: "luminovia-lms-1",
    xapi_version: "1.0.3",
    statements: [
      {
        id: "c07c53ca-88d7-4609-ac99-d8413c200667",
        timestamp: "2026-03-05T10:00:00Z",
        actor: {
          objectType: "Agent",
          account: { homePage: "https://luminovia.org", name: "a".repeat(64) },
        },
        verb: { id: "http://adlnet.gov/expapi/verbs/completed" },
        object: {
          objectType: "Activity",
          id: `https://luminovia.org/xapi/activities/course/${"b".repeat(64)}`,
        },
        result: { completion: true },
      },
    ],
  },
};

/** Mount the actual export with a disposable query client. */
function openExport() {
  const client = new QueryClient();
  const view = render(
    <QueryClientProvider client={client}>
      <CourseXapiExport actor={actor} runId={run} zone="Europe/Berlin" />
    </QueryClientProvider>,
  );
  const button = screen.getByRole("button", { name: "Download xAPI records" });
  return { button, client, unmount: view.unmount };
}

beforeEach(async () => {
  vi.resetAllMocks();
  fixture.getSession.mockResolvedValue({ data: { session }, error: null });
  await i18n.changeLanguage("en");
});
afterEach(cleanup);

it("downloads the authorised learning archive and displays only its count", async () => {
  fixture.rpc.mockResolvedValueOnce(reply);
  const { button, client } = openExport();
  await userEvent.click(button);
  expect(await screen.findByText("Downloaded 1 records.")).toBeVisible();
  expect(fixture.saveBlob).toHaveBeenCalledWith(
    expect.any(Blob),
    expect.stringMatching(/^course-xapi-.*\.json$/),
  );
  expect(fixture.rpc).toHaveBeenCalledExactlyOnceWith(
    "course_xapi_statements",
    {
      p_run_id: run,
      p_from: expect.any(String),
      p_until: expect.any(String),
    },
  );
  await waitFor(() =>
    expect(client.getMutationCache().getAll()).toHaveLength(0),
  );
});

it("discards the archive when the course tab closes before the response settles", async () => {
  let release!: () => void;
  fixture.rpc.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        release = () => resolve(reply);
      }),
  );
  const { button, client, unmount } = openExport();
  await userEvent.click(button);
  await waitFor(() => expect(fixture.rpc).toHaveBeenCalledTimes(1));
  unmount();
  await act(async () => release());
  await waitFor(() =>
    expect(client.getMutationCache().getAll()).toHaveLength(0),
  );
  expect(fixture.saveBlob).not.toHaveBeenCalled();
});
