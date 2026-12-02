/** Verify that an authorized Academy draft retains its local form across an offline transition. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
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

it("keeps the offline draft open until the user confirms closing", async () => {
  read.mockImplementation(async (name) => ({
    data:
      name === "academy_course_draft_options"
        ? { organisations: [], templates: [] }
        : [],
    error: null,
  }));
  const online = vi.spyOn(navigator, "onLine", "get").mockReturnValue(true);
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
    const title = await screen.findByLabelText("Fictional local course title");
    await user.type(title, "Unsaved local edits");
    act(() => {
      online.mockReturnValue(false);
      window.dispatchEvent(new Event("offline"));
    });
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
    online.mockRestore();
    act(() => window.dispatchEvent(new Event("online")));
    client.clear();
  }
});
