import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { AcademyDraftSchedule } from "./academy-draft-schedule";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));

it("saves an added teaching day alongside the original session without a second planner", async () => {
  const courseId = "abc00000-0000-4000-8000-000000000001";
  const sessionId = "abc00000-0000-4000-8000-000000000002";
  const initial = {
    revision: 1,
    delivery_type: "online",
    venue: "",
    time_zone: "Europe/Berlin",
    sessions: [
      {
        id: sessionId,
        starts_at: "2027-07-28T06:00:00Z",
        ends_at: "2027-07-28T11:00:00Z",
      },
    ],
  };
  rpc.mockImplementation((name: string) =>
    name === "academy_draft_schedule"
      ? { abortSignal: async () => ({ data: initial }) }
      : Promise.resolve({ data: { ...initial, revision: 2 } }),
  );
  const client = new QueryClient();
  const view = render(
    <QueryClientProvider client={client}>
      <AcademyDraftSchedule courseId={courseId} actor="manager" />
    </QueryClientProvider>,
  );
  try {
    const user = userEvent.setup();
    await user.click(screen.getByText("Termine und Kursort bearbeiten"));
    await user.click(
      await screen.findByRole("button", { name: "Termin hinzufügen" }),
    );
    const rows = view.container.querySelectorAll<HTMLInputElement>(
      'input[type="datetime-local"]',
    );
    expect(rows).toHaveLength(4);
    expect(view.container.querySelectorAll("details")).toHaveLength(1);
    expect(rows[0]).toHaveValue("2027-07-28T08:00");
    fireEvent.change(rows[2], { target: { value: "2027-07-29T08:00" } });
    fireEvent.change(rows[3], { target: { value: "2027-07-29T13:00" } });
    fireEvent.submit(rows[3].closest("form")!);
    await waitFor(() =>
      expect(rpc).toHaveBeenCalledWith("academy_save_draft_schedule", {
        p_course_id: courseId,
        p_expected_revision: 1,
        p_payload: expect.objectContaining({
          sessions: [
            expect.objectContaining({ id: sessionId }),
            {
              id: null,
              starts_at: expect.stringMatching(/^2027-07-29T06:00:00/),
              ends_at: expect.stringMatching(/^2027-07-29T11:00:00/),
            },
          ],
        }),
      }),
    );
  } finally {
    view.unmount();
    client.clear();
  }
});
