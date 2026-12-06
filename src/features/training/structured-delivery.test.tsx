/** Verify the displayed delivery draft while the database confirms a revision. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import StructuredDelivery from "./structured-delivery";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));
const instructions = "Fictional teaching notes";
const session = {
  id: "c3490000-0000-4000-8000-000000000001",
  starts_at: "2030-02-01T08:00:00Z",
  ends_at: "2030-02-01T09:00:00Z",
  effective: { mode: "online" },
  override: { teaching_instructions: "Fictional session notes" },
};
const initial = {
  organisation_id: null,
  revision: 1,
  mode: "online",
  can_edit: true,
  overrides_enabled: true,
  defaults: { mode: "online", teaching_instructions: instructions },
  sessions: [session],
};
afterEach(() => {
  cleanup();
  rpc.mockReset();
});

it.each(["confirmed", "failed"] as const)(
  "preserves editable delivery and session inputs while a save is %s",
  async (state) => {
    await i18n.changeLanguage("en");
    let finish!: (reply: {
      data: typeof initial | null;
      error: Error | null;
    }) => void;
    const response = new Promise((resolve) => {
      finish = resolve;
    });
    rpc.mockImplementation((name) =>
      name === "save_training_delivery"
        ? response
        : { abortSignal: async () => ({ data: initial, error: null }) },
    );
    const client = new QueryClient();
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={client}>
        <StructuredDelivery
          actor="fictional-manager"
          course="fictional-course"
          zone="UTC"
          allowEdit
          renderSchedule={(sessionDetails) => (
            <section aria-label="Course schedule">
              <span>1 February 2030</span>
              {sessionDetails?.(session.id)}
            </section>
          )}
        />
      </QueryClientProvider>,
    );
    try {
      expect(await screen.findByText("Online")).toBeVisible();
      expect(screen.queryByLabelText("Teaching instructions")).toBeNull();
      await user.click(screen.getByText("Edit venues and meeting links"));
      const [courseNotes, sessionNotes] = await screen.findAllByLabelText(
        "Teaching instructions",
      );
      const disclosure = sessionNotes.closest("details")!;
      await user.click(disclosure.querySelector("summary")!);
      await user.type(courseNotes, " updated");
      const save = screen.getByRole("button", { name: "Save delivery" });
      await user.click(save);
      expect(courseNotes).toBeDisabled();
      expect(sessionNotes).toBeDisabled();
      expect(screen.getByRole("checkbox")).toBeDisabled();
      expect(save).toBeDisabled();
      await act(async () =>
        finish(
          state === "confirmed"
            ? {
                data: {
                  ...initial,
                  revision: 2,
                  defaults: {
                    ...initial.defaults,
                    teaching_instructions: instructions + " updated",
                  },
                },
                error: null,
              }
            : { data: null, error: new Error("Unavailable") },
        ),
      );
      const updated = (
        await screen.findAllByLabelText("Teaching instructions")
      )[0];
      expect(updated).toHaveValue(instructions + " updated");
      expect(updated).toBeEnabled();
    } finally {
      client.clear();
    }
  },
);
