/** Check the upload/link split and exact version in the rendered readiness row. */
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import type { TeachingOutline } from "./schema";
import { TeachingOutlinePreparation } from "./teaching-outline";
import "./i18n";

const fake = vi.hoisted(() => ({
  upload: vi.fn(),
  save: vi.fn(),
  refresh: vi.fn(),
  read: vi.fn(),
  download: vi.fn(),
}));
vi.mock("../files/api", () => ({
  acceptedFiles: ".txt",
  uploadDocument: fake.upload,
}));
vi.mock("./api", () => ({
  saveCourseTeachingOutline: fake.save,
  refreshReadiness: fake.refresh,
}));
vi.mock("../learning/api", () => ({ readPortalDocument: fake.read }));
vi.mock("../../lib/blob-download", () => ({ saveBlob: fake.download }));

const run = "e8000000-0000-4000-8000-000000000010";
const teacher = "e8000000-0000-4000-8000-000000000002";
const version = "e8000000-0000-4000-8000-000000000020";
const manager = "e8000000-0000-4000-8000-000000000001";
const client = new QueryClient();

function show(changes: Partial<TeachingOutline> = {}, actor = teacher) {
  render(
    <QueryClientProvider client={client}>
      <TeachingOutlinePreparation
        actor={actor}
        course={{
          id: run,
          can_manage: actor === manager,
          teaching_outlines: [
            {
              lecturer_id: teacher,
              display_name: "Fictional teacher",
              revision: 0,
              can_upload: true,
              document: null,
              ...changes,
            },
          ],
        }}
      />
    </QueryClientProvider>,
  );
}

beforeEach(async () => {
  vi.clearAllMocks();
  await i18n.changeLanguage("de");
});
afterEach(() => {
  cleanup();
  client.clear();
});

it("retains a completed scan for a retry and refreshes only after the outline is linked", async () => {
  fake.upload.mockResolvedValue({
    status: "clean",
    current_version_id: version,
  });
  fake.save
    .mockRejectedValueOnce(new Error("network error"))
    .mockResolvedValueOnce(1);
  const user = userEvent.setup();
  show();
  const chooser = screen.getByLabelText("Unterrichtsablauf auswählen");
  const upload = screen.getByRole("button", {
    name: "Unterrichtsablauf hochladen",
  });
  expect(upload).toBeDisabled();
  const file = new File(["Fictional outline"], "outline.txt", {
    type: "text/plain",
  });
  await user.upload(chooser, file);
  await user.click(upload);
  await screen.findByText(
    "Der Unterrichtsablauf konnte nicht gespeichert werden.",
  );
  expect(fake.refresh).not.toHaveBeenCalled();
  await user.click(upload);
  await screen.findByText("Die Änderung wurde vom Server bestätigt.");
  expect(fake.upload).toHaveBeenCalledTimes(1);
  expect(fake.upload).toHaveBeenCalledWith(
    file,
    expect.objectContaining({
      scope: "personal",
      kind: "material",
      expectedActor: teacher,
    }),
  );
  expect(fake.save.mock.calls).toEqual([
    [run, version, 0],
    [run, version, 0],
  ]);
  expect(fake.refresh).toHaveBeenCalledTimes(1);
  expect(chooser).toHaveValue("");
});

it("lets management download the scoped version without another author's uploader", async () => {
  const blob = new Blob(["Fictional outline"]);
  fake.read.mockResolvedValue(blob);
  const user = userEvent.setup();
  show({ document: { name: "outline.txt", version_id: version } }, manager);
  expect(
    screen.queryByLabelText(/Unterrichtsablauf auswählen/),
  ).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "outline.txt" }));
  await waitFor(() =>
    expect(fake.download).toHaveBeenCalledWith(blob, "outline.txt"),
  );
  expect(fake.read).toHaveBeenCalledWith(
    { kind: "teaching_outline", id: run, version_id: version },
    undefined,
    manager,
  );
});
