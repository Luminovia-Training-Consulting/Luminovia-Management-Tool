import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../lib/i18n";
import { JobRelatedNavigation } from "./related-navigation";

const { rpc, lms } = vi.hoisted(() => ({
  rpc: vi.fn(),
  lms: { on: true as boolean | undefined },
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));
vi.mock("../learning/platform-lms-access", () => ({
  useInternalLmsAvailability: () => lms.on,
}));
const job = "a1000000-0000-4000-8000-000000000001";
const course = "a1000000-0000-4000-8000-000000000002";
const room = "a1000000-0000-4000-8000-000000000003";
afterEach(() => {
  cleanup();
  rpc.mockReset();
  lms.on = true;
});
it("shows exact authorized destinations and removes retained links on revocation", async () => {
  await i18n.changeLanguage("de");
  rpc.mockImplementation(() => ({
    abortSignal: async () => ({
      data: {
        course_id: course,
        rooms: [{ id: room, kind: "lecturer_course" }],
      },
      error: null,
    }),
  }));
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <JobRelatedNavigation actor="actor" jobId={job} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(
    await screen.findByRole("link", { name: "Kursarbeitsraum öffnen" }),
  ).toHaveAttribute("href", `/courses/${course}/workspace`);
  const tools = screen.getByText("Kurs & Chat");
  expect(tools.closest("details")).not.toHaveAttribute("open");
  const user = userEvent.setup();
  await user.click(tools);
  expect(
    screen.getByRole("link", { name: "Dozierenden-Chat öffnen" }),
  ).toHaveAttribute("href", `/chats?room=${room}`);
  expect(
    screen.queryByRole("link", { name: "Kursbereitschaft" }),
  ).not.toBeInTheDocument();
  await user.tab();
  await user.keyboard("{Escape}");
  expect(tools).toHaveFocus();
  expect(tools.closest("details")).not.toHaveAttribute("open");
  await user.click(tools);
  expect(rpc).toHaveBeenCalledWith("job_related_navigation", { p_job_id: job });
  rpc.mockImplementation(() => ({
    abortSignal: async () => ({ data: null, error: { code: "42501" } }),
  }));
  await client.invalidateQueries({
    queryKey: ["job-related-navigation", "actor", job],
  });
  await waitFor(() =>
    expect(
      screen.queryByRole("link", { name: "Kursarbeitsraum öffnen" }),
    ).not.toBeInTheDocument(),
  );
  expect(
    screen.queryByRole("link", { name: "Dozierenden-Chat öffnen" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("link", { name: "Kursbereitschaft" }),
  ).not.toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "Erneut versuchen" }),
  ).toBeVisible();
  client.clear();
});
it("does not fabricate links for an unassigned actor and supports English", async () => {
  await i18n.changeLanguage("en");
  rpc.mockImplementation(() => ({
    abortSignal: async () => ({
      data: { course_id: null, rooms: [] },
      error: null,
    }),
  }));
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <JobRelatedNavigation actor="actor" jobId={job} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await waitFor(() => expect(rpc).toHaveBeenCalled());
  await waitFor(() =>
    expect(
      screen.queryByRole("navigation", { name: "Related areas" }),
    ).not.toBeInTheDocument(),
  );
  client.clear();
});

it.each([false, undefined])(
  "limits cached course links when LMS capability is %s",
  async (availability) => {
    await i18n.changeLanguage("de");
    rpc.mockImplementation(() => ({
      abortSignal: async () => ({
        data: {
          course_id: course,
          rooms: [
            { id: room, kind: "lecturer_course" },
            {
              id: "a1000000-0000-4000-8000-000000000004",
              kind: "participant_course",
            },
          ],
        },
        error: null,
      }),
    }));
    const client = new QueryClient();
    const view = () => (
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <JobRelatedNavigation actor="actor" jobId={job} />
        </MemoryRouter>
      </QueryClientProvider>
    );
    const { rerender } = render(view());
    expect(
      await screen.findByRole("link", { name: "Kursarbeitsraum öffnen" }),
    ).toBeVisible();
    lms.on = availability;
    rerender(view());
    expect(
      screen.queryByRole("link", { name: "Kursarbeitsraum öffnen" }),
    ).toBeNull();
    await userEvent.click(screen.getByText("Auftragschat"));
    expect(
      screen.getByRole("link", { name: "Dozierenden-Chat öffnen" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("link", { name: "Teilnehmenden-Chat öffnen" }),
    ).toBeNull();
    client.clear();
  },
);

it("shows Kursbereitschaft status badge and link when authorized and hides on revocation", async () => {
  await i18n.changeLanguage("de");
  let denied = false;
  rpc.mockImplementation((name: string) => ({
    abortSignal: async () =>
      name === "job_related_navigation"
        ? { data: { course_id: course, rooms: [] }, error: null }
        : denied
          ? { data: null, error: { code: "42501" } }
          : {
              data: [
                {
                  id: course,
                  title: "Kurs",
                  percentage: 50,
                  completed_count: 2,
                  applicable_count: 4,
                },
              ],
              error: null,
            },
  }));
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <JobRelatedNavigation actor="actor" jobId={job} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  const link = await screen.findByRole("link", {
    name: /Kursbereitschaft.*2\/4/,
  });
  expect(link).toHaveAttribute("href", `/readiness/${course}`);
  denied = true;
  await client.invalidateQueries({
    queryKey: ["readiness", "actor", "card-summary"],
  });
  await waitFor(() =>
    expect(
      screen.queryByRole("link", { name: /Kursbereitschaft/ }),
    ).not.toBeInTheDocument(),
  );
  client.clear();
});
