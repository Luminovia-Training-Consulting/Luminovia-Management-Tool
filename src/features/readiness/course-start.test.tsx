import { afterEach, expect, it, vi } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import i18n from "../../lib/i18n";
import { CourseStartPanel } from "./course-start";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));

const run = "be640a54-e3ba-4e67-ad59-a86b02ad98e1";
const people = [
  { id: "0bede118-b3be-4e56-a805-f98284940a9d", name: "Fictional original" },
  { id: "f842d44b-85d2-4832-a094-6716887de013", name: "Fictional draft" },
  { id: "b2877792-39a4-4a46-a551-3ffa6783614e", name: "Fictional new owner" },
];
const key = ["course-start", "fictional-manager", run];
const responsibilityPath = `/readiness/${run}#course-start-responsibility`;
const snapshot = (version: number, owner: (typeof people)[number]) => ({
  can_manage: true,
  staff: people,
  items: [
    {
      id: run,
      title: "Fictional course",
      starts_at: null,
      time_zone: "Australia/Brisbane",
      deadline: null,
      status: "unscheduled",
      missing: [],
      responsible: owner.name,
      backup: null,
      version,
      responsible_id: owner.id,
      backup_id: null,
    },
  ],
});

let client: QueryClient;
afterEach(() => {
  cleanup();
  client?.clear();
  rpc.mockReset();
});

it("keeps an unsaved change across a background refresh and requires review before saving against the newer version", async () => {
  await i18n.changeLanguage("de");
  const user = userEvent.setup();
  let server = snapshot(1, people[0]);
  rpc.mockImplementation((name: string) => {
    if (name === "course_start_planning")
      return {
        abortSignal: async () => ({
          data: structuredClone(server),
          error: null,
        }),
      };
    server = snapshot(3, people[1]);
    return { data: 3, error: null };
  });
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <MemoryRouter>
      <QueryClientProvider client={client}>
        <CourseStartPanel actor="fictional-manager" run={run} />
      </QueryClientProvider>
    </MemoryRouter>,
  );

  await user.click(await screen.findByText("Zuständigkeit bearbeiten"));
  const owner = await screen.findByRole("combobox", {
    name: "Verantwortlich für den Kursstart",
  });
  await user.selectOptions(owner, people[1].id);
  server = snapshot(2, people[2]);
  await act(async () => {
    client.setQueryData(key, server);
  });
  await screen.findByText(/Die Zuständigkeit wurde inzwischen geändert/);
  expect(owner).toHaveValue(people[1].id);
  const save = screen.getByRole("button", { name: "Zuständigkeit speichern" });
  expect(save).toBeDisabled();

  await user.click(
    screen.getByRole("button", {
      name: "Entwurf verwerfen und aktuellen Stand übernehmen",
    }),
  );
  expect(owner).toHaveValue(people[2].id);
  await user.selectOptions(owner, people[1].id);
  await user.click(save);
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("set_course_start_responsibility", {
      p_course_run_id: run,
      p_responsible: people[1].id,
      p_backup: null,
      p_version: 2,
    }),
  );
});

it("keeps the preparation link and opens the exact responsibility editor from the course-start list", async () => {
  await i18n.changeLanguage("de");
  const user = userEvent.setup();
  const data = snapshot(1, people[0]);
  rpc.mockReturnValue({ abortSignal: async () => ({ data, error: null }) });
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <MemoryRouter initialEntries={["/control-center"]}>
      <QueryClientProvider client={client}>
        <Routes>
          <Route
            path="/control-center"
            element={<CourseStartPanel actor="fictional-manager" />}
          />
          <Route
            path="/readiness/:id"
            element={<CourseStartPanel actor="fictional-manager" run={run} />}
          />
        </Routes>
      </QueryClientProvider>
    </MemoryRouter>,
  );

  expect(
    await screen.findByRole("link", { name: "Fictional course" }),
  ).toHaveAttribute("href", `/courses?run=${run}#course-preparation`);
  const edit = screen.getByRole("link", {
    name: "Zuständigkeit bearbeiten für Fictional course",
  });
  expect(edit).toHaveAttribute("href", responsibilityPath);
  await user.click(edit);
  const owner = await screen.findByRole("combobox", {
    name: "Verantwortlich für den Kursstart",
  });
  expect(owner).toBeVisible();
  expect(owner).toHaveValue(people[0].id);
  expect(screen.getByText("Zuständigkeit bearbeiten")).toHaveFocus();
  expect(rpc).toHaveBeenCalledWith(
    "course_start_planning",
    { p_course_run_id: run },
    { get: true },
  );
});

it.each(["/control-center", responsibilityPath])(
  "keeps responsibility editing unavailable for a read-only viewer at %s",
  async (path) => {
    await i18n.changeLanguage("de");
    const data = { ...snapshot(1, people[0]), can_manage: false, staff: [] };
    rpc.mockReturnValue({ abortSignal: async () => ({ data, error: null }) });
    client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <MemoryRouter initialEntries={[path]}>
        <QueryClientProvider client={client}>
          <CourseStartPanel
            actor="fictional-viewer"
            run={path === responsibilityPath ? run : undefined}
          />
        </QueryClientProvider>
      </MemoryRouter>,
    );

    expect(await screen.findByText(people[0].name)).toBeVisible();
    expect(
      screen.queryByRole("link", { name: /Zuständigkeit bearbeiten/ }),
    ).toBeNull();
    expect(screen.queryByRole("combobox")).toBeNull();
  },
);
