/** Pending edits stay visible until the user finishes or confirms closing the draft. */
import {
  QueryClient,
  QueryClientProvider,
  QueryObserver,
} from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { expect, it, vi } from "vitest";
import { AcademyCourseDraft } from "./academy-draft";

const read = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc: (name: string) => ({ abortSignal: () => read(name) }) }),
}));

// A real uncontrolled field detects a remount independently of the RunForm UI.
vi.mock("../operations/course-editor", () => ({
  RunForm: ({
    onDraftPendingChange,
  }: {
    onDraftPendingChange: (pending: boolean) => void;
  }) => (
    <input
      aria-label="Fictional local course title"
      onChange={() => onDraftPendingChange(true)}
    />
  ),
}));

vi.mock("../operations/course-creator-drafts", () => ({
  CourseCreatorDraftLibrary: ({
    onContinue,
  }: {
    onContinue: (draft: { course_run_id: string }) => void;
  }) => (
    <button onClick={() => onContinue({ course_run_id: "fictional-course" })}>
      Open saved course
    </button>
  ),
}));

it("keeps unsaved edits until the user confirms closing", async () => {
  read.mockImplementation(async (name) => ({
    data:
      name === "academy_course_draft_options"
        ? { organisations: [], templates: [] }
        : [],
    error: null,
  }));
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const creator = "c3490000-0000-4000-8000-000000000001";
  const page = render(
    <QueryClientProvider client={client}>
      <MemoryRouter
        initialEntries={[`/learning?creator=${creator}&startCreator=1`]}
      >
        <AcademyCourseDraft actor="fictional-manager" />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  try {
    const user = userEvent.setup();
    const title = await screen.findByLabelText(
      "Fictional local course title",
      {},
      { timeout: 5000 },
    );
    expect(screen.getByRole("dialog")).toHaveAttribute("data-wide", "true");
    await user.type(title, "Unsaved local edits");
    expect(screen.getByLabelText("Fictional local course title")).toBe(title);
    expect(title).toHaveValue("Unsaved local edits");

    await user.keyboard("{Escape}");
    const resume = await screen.findByRole("button", {
      name: "Weiterbearbeiten",
    });
    await user.click(resume);
    expect(screen.getByLabelText("Fictional local course title")).toBe(title);
    expect(title).toHaveValue("Unsaved local edits");

    await user.keyboard("{Escape}");
    await user.click(
      await screen.findByRole("button", { name: "Trotzdem schließen" }),
    );
    expect(screen.queryByLabelText("Fictional local course title")).toBeNull();
  } finally {
    page.unmount();
    client.clear();
  }
});

it("opens a saved course without waiting for the catalogue to refresh", async () => {
  read.mockResolvedValue({
    data: { organisations: [], templates: [] },
    error: null,
  });
  const client = new QueryClient();
  const query = vi
    .fn()
    .mockResolvedValueOnce([])
    .mockImplementation(() => new Promise(() => {}));
  const observer = new QueryObserver(client, {
    queryKey: ["course-workspaces", "fictional-manager"],
    queryFn: query,
    staleTime: Infinity,
  });
  const unsubscribe = observer.subscribe(() => {});
  try {
    await waitFor(() =>
      expect(observer.getCurrentResult().isSuccess).toBe(true),
    );
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter initialEntries={["/learning"]}>
          <Routes>
            <Route
              path="/learning"
              element={<AcademyCourseDraft actor="fictional-manager" />}
            />
            <Route
              path="/courses/fictional-course/workspace"
              element={<h1>Authorized destination</h1>}
            />
          </Routes>
        </MemoryRouter>
      </QueryClientProvider>,
    );
    await userEvent.click(
      await screen.findByRole("button", { name: "Open saved course" }),
    );
    expect(
      await screen.findByRole("heading", { name: "Authorized destination" }),
    ).toBeVisible();
    expect(query).toHaveBeenCalledOnce();
    expect(observer.getCurrentResult().isStale).toBe(true);
  } finally {
    unsubscribe();
    client.clear();
  }
});
