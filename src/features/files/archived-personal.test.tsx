/** Actor-owned archive UI uses confirmed server replies and keeps failures retryable. */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../lib/i18n";
import { ArchivedPersonalMaterials } from "./archived-personal";

const documentId = "a9bfdb1a-5094-41ee-80db-faf7161a184a";
const fake = vi.hoisted(() => ({ rpc: vi.fn() }));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: (...args: unknown[]) => {
      const result = fake.rpc(...args);
      if (args[0] !== "archived_personal_materials" || result?.abortSignal)
        return result;
      const request = Promise.resolve(result);
      return Object.assign(request, { abortSignal: () => request });
    },
  }),
}));
const client = new QueryClient({
  defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
});
beforeEach(async () => {
  await i18n.changeLanguage("de");
  fake.rpc.mockReset();
  client.clear();
});
afterEach(() => {
  cleanup();
  client.clear();
});

function view() {
  return render(
    <QueryClientProvider client={client}>
      <ArchivedPersonalMaterials actor="fictional-actor" />
    </QueryClientProvider>,
  );
}

it("shows only confirmed archive results and restores after explicit confirmation", async () => {
  const user = userEvent.setup();
  let resolveRestore!: (value: unknown) => void;
  fake.rpc.mockImplementation((name: string) =>
    name === "archived_personal_materials"
      ? Promise.resolve({
          data: [
            {
              id: documentId,
              original_name: "Fictional.txt",
              archived_at: "2035-01-01T00:00:00Z",
            },
          ],
          error: null,
        })
      : new Promise((resolve) => {
          resolveRestore = resolve;
        }),
  );
  view();
  expect(fake.rpc).not.toHaveBeenCalled();
  await user.click(
    screen.getByRole("button", { name: "Archivierte eigene Materialien" }),
  );
  expect(screen.getByRole("dialog")).toHaveAttribute("data-wide", "true");
  await user.click(
    await screen.findByRole("button", {
      name: "Fictional.txt wiederherstellen",
    }),
  );
  const confirm = screen.getByRole("dialog", {
    name: "Material wiederherstellen?",
  });
  await user.click(
    within(confirm).getByRole("button", {
      name: "Fictional.txt wiederherstellen",
    }),
  );
  expect(fake.rpc).toHaveBeenCalledWith("restore_personal_material", {
    p_id: documentId,
  });
  expect(
    within(confirm).getByRole("button", {
      name: "Fictional.txt wiederherstellen",
    }),
  ).toBeDisabled();
  expect(screen.queryByRole("status")).not.toBeInTheDocument();
  resolveRestore({ error: null });
  expect(await screen.findByRole("status")).toHaveTextContent(
    "Material wiederhergestellt.",
  );
});
it("preserves the confirmation and reports failure without claiming success", async () => {
  const user = userEvent.setup();
  fake.rpc.mockImplementation(async (name: string) =>
    name === "archived_personal_materials"
      ? {
          data: [
            {
              id: documentId,
              original_name: "Fictional.txt",
              archived_at: "2035-01-01T00:00:00Z",
            },
          ],
          error: null,
        }
      : { data: null, error: { code: "42501" } },
  );
  view();
  await user.click(
    screen.getByRole("button", { name: "Archivierte eigene Materialien" }),
  );
  await user.click(
    await screen.findByRole("button", {
      name: "Fictional.txt wiederherstellen",
    }),
  );
  const confirm = screen.getByRole("dialog", {
    name: "Material wiederherstellen?",
  });
  await user.click(
    within(confirm).getByRole("button", {
      name: "Fictional.txt wiederherstellen",
    }),
  );
  expect(await within(confirm).findByRole("alert")).toHaveTextContent(
    "nicht bestätigt",
  );
  expect(screen.queryByRole("status")).not.toBeInTheDocument();
});
it("provides English recovery labels", async () => {
  await i18n.changeLanguage("en");
  fake.rpc.mockResolvedValue({ data: [], error: null });
  const user = userEvent.setup();
  view();
  await user.click(
    screen.getByRole("button", { name: "Archived personal materials" }),
  );
  expect(
    await screen.findByText("No restorable materials found."),
  ).toBeVisible();
});

const firstPage = Array.from({ length: 30 }, (_, index) => ({
  id: `aaaaaaaa-aaaa-4aaa-8aaa-${String(index).padStart(12, "0")}`,
  original_name: `Fictional archived ${index}.txt`,
  archived_at: "2035-01-01T00:00:00Z",
}));

// Exercise cursor failure separately from reloading the archive after loss of access.
it.each([
  ["network failure", "", 0, true],
  ["gateway outage", "", 503, true],
  ["permission denial", "42501", 403, false],
  ["session denial", "PGRST301", 401, false],
  ["unexpected server error", "", 500, false],
] as const)(
  "handles a second-page %s",
  async (_label, code, status, preserveLoaded) => {
    const user = userEvent.setup();
    fake.rpc
      .mockResolvedValueOnce({ data: firstPage, error: null })
      .mockResolvedValueOnce({ data: null, error: { code }, status })
      .mockResolvedValueOnce({
        data: [
          {
            id: documentId,
            original_name: "Additional material.txt",
            archived_at: "2034-12-31T00:00:00Z",
          },
        ],
        error: null,
      });
    view();
    await user.click(
      screen.getByRole("button", { name: "Archivierte eigene Materialien" }),
    );
    const first = await screen.findByRole("button", {
      name: "Fictional archived 0.txt wiederherstellen",
    });
    await user.click(screen.getByRole("button", { name: "Weitere laden" }));
    const retry = await screen.findByRole("button", {
      name: preserveLoaded
        ? "Weitere Ergebnisse erneut laden"
        : "Erneut versuchen",
    });
    if (!preserveLoaded) {
      expect(first).not.toBeInTheDocument();
      return;
    }
    expect(first).toBeVisible();
    await user.click(retry);
    expect(
      await screen.findByRole("button", {
        name: "Additional material.txt wiederherstellen",
      }),
    ).toBeVisible();
    expect(first).toBeVisible();
    expect(fake.rpc.mock.calls[2]).toEqual(fake.rpc.mock.calls[1]);
  },
);

it("closes a material confirmation after the archive denies revalidation", async () => {
  fake.rpc
    .mockResolvedValueOnce({ data: firstPage.slice(0, 1), error: null })
    .mockResolvedValue({ data: null, error: { code: "42501" }, status: 403 });
  const user = userEvent.setup();
  view();
  await user.click(
    screen.getByRole("button", { name: "Archivierte eigene Materialien" }),
  );
  await user.click(
    await screen.findByRole("button", {
      name: "Fictional archived 0.txt wiederherstellen",
    }),
  );
  expect(
    screen.getByRole("dialog", { name: "Material wiederherstellen?" }),
  ).toBeVisible();

  await client.invalidateQueries({
    queryKey: ["archived-personal-materials", "fictional-actor"],
    exact: true,
  });
  const receipt = await screen.findByText("Erneut versuchen");
  expect(receipt).toBeVisible();
  expect(
    screen.queryByRole("dialog", { name: "Material wiederherstellen?" }),
  ).toBeNull();
  expect(screen.queryByText("Fictional archived 0.txt")).toBeNull();
});

it("aborts an in-flight archive read when its dialog closes", async () => {
  let signal: AbortSignal | undefined;
  let finish!: (value: unknown) => void;
  const response = new Promise((resolve) => {
    finish = resolve;
  });
  fake.rpc.mockReturnValue(
    Object.assign(response, {
      abortSignal(value: AbortSignal) {
        signal = value;
        return response;
      },
    }),
  );
  const user = userEvent.setup();
  view();
  await user.click(
    screen.getByRole("button", { name: "Archivierte eigene Materialien" }),
  );
  try {
    expect(fake.rpc).toHaveBeenCalledWith(
      "archived_personal_materials",
      expect.anything(),
    );
    await user.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Schließen",
      }),
    );
    expect(signal?.aborted).toBe(true);
    expect(screen.queryByRole("dialog")).toBeNull();
  } finally {
    finish({ data: [], error: null });
  }
});
