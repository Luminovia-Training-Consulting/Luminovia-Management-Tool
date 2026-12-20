/** Test the normal staff action and the file editor on the same scoped RPC adapter. */
import type { Session } from "@supabase/supabase-js";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import {
  QueryClient,
  QueryClientProvider,
  QueryObserver,
} from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { RecordPlanningTool } from "./record-tool";
import {
  calendarCommandsSchema,
  editableJobValues,
  jobEditSnapshotSchema,
  readRecordPackage,
  type JsonRecordKind,
} from "./contracts";
import { calendarExample, planningExample } from "./files";

const api = vi.hoisted(() => ({
  readPlanningRecord: vi.fn(),
  applyPlanningRecord: vi.fn(),
}));
vi.mock("./api", () => api);
vi.mock("../../lib/online", () => ({ useOnline: () => true }));

const id = "32561f3d-af00-4779-bbef-ba75504d263a";
const session = { user: { id: "manager" }, access_token: "fixture" } as Session;

function mount(showForm = false, lookup = false, outerSubmit = vi.fn()) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <form onSubmit={outerSubmit}>
          <RecordPlanningTool
            session={session}
            kind="job"
            id={lookup ? undefined : id}
            showForm={showForm}
          />
        </form>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

beforeEach(async () => {
  vi.clearAllMocks();
  await i18n.changeLanguage("de");
  api.readPlanningRecord.mockResolvedValue({
    kind: "job",
    data: {
      job_id: id,
      version: 3,
      assignment_id: "32561f3d-af00-4779-bbef-ba75504d263b",
      can_edit_compensation: true,
      can_edit_gross: false,
      fields: {
        title: "Excel",
        amount: 80,
        total_amount: 80,
        rate_unit: "fixed_total",
        status: "filled",
        gross_amount: 160,
      },
    },
  });
  api.applyPlanningRecord.mockResolvedValue({ job_id: id, version: 4 });
});
afterEach(cleanup);

describe("JSON planning examples", () => {
  it("includes fixed-day pricing for an eligible unaccepted offer and accepts exact cents", () => {
    const snapshot = jobEditSnapshotSchema.parse({
      job_id: id,
      version: 3,
      assignment_id: null,
      can_edit_compensation: false,
      can_edit_gross: false,
      fields: {
        title: "Fictional offer",
        platform_share_per_teaching_day: null,
      },
    });
    expect(editableJobValues(snapshot)).toHaveProperty(
      "platform_share_per_teaching_day",
      null,
    );
    expect(
      editableJobValues({ ...snapshot, assignment_id: id }),
    ).not.toHaveProperty("platform_share_per_teaching_day");
    const change = {
      ...planningExample("job"),
      changes: { platform_share_per_teaching_day: 111.11 },
    };
    expect(readRecordPackage(change).changes).toEqual(change.changes);
    expect(() =>
      readRecordPackage({
        ...change,
        changes: { platform_share_per_teaching_day: 111.111 },
      }),
    ).toThrow();
  });

  it.each<JsonRecordKind>([
    "job",
    "company",
    "company_lms",
    "lecturer",
    "course_template",
    "course_run",
  ])("validates the %s example", (kind) =>
    expect(readRecordPackage(planningExample(kind)).kind).toBe(kind),
  );
  it.each(["personal", "availability", "global"] as const)(
    "validates %s calendar examples",
    (scope) => {
      expect(calendarCommandsSchema.parse(calendarExample(scope)).scope).toBe(
        scope,
      );
    },
  );
  it("rejects calendar creation with an existing update identity", () => {
    const example = calendarExample("personal");
    example.operations[0] = { ...example.operations[0] };
    expect(
      calendarCommandsSchema.safeParse({
        ...example,
        operations: [{ ...example.operations[0], id }],
      }).success,
    ).toBe(false);
  });
  it("enforces company.tags, topic_ids, revision format, non-empty changes, reason length, and course_run zone/schedule rules", () => {
    expect(() =>
      readRecordPackage({
        ...planningExample("company"),
        target: { id, revision: "not-hex" },
      }),
    ).toThrow();
    expect(() =>
      readRecordPackage({
        ...planningExample("company"),
        target: { id, revision: "A".repeat(64) },
      }),
    ).toThrow();
    expect(() =>
      readRecordPackage({
        ...planningExample("job"),
        target: { id, revision: 0 },
      }),
    ).toThrow();
    expect(() =>
      readRecordPackage({ ...planningExample("company"), changes: {} }),
    ).toThrow();
    expect(() =>
      readRecordPackage({ ...planningExample("job"), reason: "abc" }),
    ).toThrow();
    expect(
      readRecordPackage({ ...planningExample("job"), reason: "" }).reason,
    ).toBe("");
    expect(
      readRecordPackage({ ...planningExample("job"), reason: "Korrigiert" })
        .reason,
    ).toBe("Korrigiert");
    expect(() =>
      readRecordPackage({
        ...planningExample("company"),
        changes: { tags: Array.from({ length: 21 }, (_, idx) => `t${idx}`) },
      }),
    ).toThrow();
    expect(() =>
      readRecordPackage({
        ...planningExample("company"),
        changes: { tags: ["x".repeat(61)] },
      }),
    ).toThrow();
    expect(() =>
      readRecordPackage({
        ...planningExample("lecturer"),
        changes: {
          expertise_topic_ids: Array.from({ length: 51 }, () => id),
        },
      }),
    ).toThrow();
    expect(() =>
      readRecordPackage({
        ...planningExample("course_run"),
        changes: { time_zone: "Not/A_Zone" },
      }),
    ).toThrow();
    expect(() =>
      readRecordPackage({
        ...planningExample("course_run"),
        changes: {
          sessions: [
            {
              starts_at: "2027-10-25T10:00:00+02:00",
              ends_at: "2027-10-25T12:00:00+02:00",
            },
            {
              starts_at: "2027-10-25T11:00:00+02:00",
              ends_at: "2027-10-25T13:00:00+02:00",
            },
          ],
        },
      }),
    ).toThrow();
    expect(
      calendarCommandsSchema.safeParse({
        ...calendarExample("global"),
        operations: [{ action: "delete", id, expected_version: 1 }],
      }).success,
    ).toBe(false);
    expect(
      calendarCommandsSchema.safeParse({
        ...calendarExample("personal"),
        operations: [{ action: "publish", id, expected_version: 1 }],
      }).success,
    ).toBe(false);
    expect(
      calendarCommandsSchema.safeParse({
        ...calendarExample("availability"),
        operations: [{ action: "create", values: { title: "Wrong field" } }],
      }).success,
    ).toBe(false);
  });
});

it("submits a staff change from the normal editor with one save and no approval prompt", async () => {
  const outerSubmit = vi.fn();
  mount(true, false, outerSubmit);
  fireEvent.click(screen.getByRole("button", { name: "Auftrag bearbeiten" }));
  const title = await screen.findByLabelText("Titel");
  expect(screen.queryByLabelText("JSON-Datei bearbeiten")).toBeNull();
  expect(screen.queryByLabelText("Unternehmenspreis je Einheit")).toBeNull();
  fireEvent.change(title, { target: { value: "Excel für Fortgeschrittene" } });
  fireEvent.click(
    screen.getByRole("button", { name: "Änderungen übernehmen" }),
  );
  await waitFor(() =>
    expect(api.applyPlanningRecord).toHaveBeenCalledWith(
      session,
      expect.objectContaining({
        target: { id, revision: 3 },
        changes: { title: "Excel für Fortgeschrittene" },
      }),
      expect.any(String),
    ),
  );
  expect(
    await screen.findByText("Änderungen wurden übernommen."),
  ).toBeVisible();
  expect(outerSubmit).not.toHaveBeenCalled();
});

it("keeps a confirmed flat fee simple and closes while the course catalogue reloads once", async () => {
  const client = mount(true);
  let finishCatalogue: (value: string[]) => void = () => {};
  const readCatalogue = vi
    .fn()
    .mockResolvedValueOnce(["Current course"])
    .mockImplementationOnce(
      () =>
        new Promise<string[]>((resolve) => {
          finishCatalogue = resolve;
        }),
    );
  const catalogue = new QueryObserver(client, {
    queryKey: ["operations", "runs", session.user.id],
    queryFn: readCatalogue,
  });
  const stop = catalogue.subscribe(() => {});
  try {
    await waitFor(() =>
      expect(catalogue.getCurrentResult().isSuccess).toBe(true),
    );
    fireEvent.click(screen.getByRole("button", { name: "Auftrag bearbeiten" }));
    const fee = await screen.findByLabelText("Honorar gesamt");
    expect(screen.queryByLabelText("Honorar je Einheit")).toBeNull();
    fireEvent.change(fee, { target: { value: "120" } });
    fireEvent.click(
      screen.getByRole("button", { name: "Änderungen übernehmen" }),
    );
    expect(
      await screen.findByText("Änderungen wurden übernommen."),
    ).toBeVisible();
    expect(api.applyPlanningRecord).toHaveBeenCalledWith(
      session,
      expect.objectContaining({ changes: { total_amount: 120 } }),
      expect.any(String),
    );
    expect(catalogue.getCurrentResult().isFetching).toBe(true);
    expect(readCatalogue).toHaveBeenCalledTimes(2);
    fireEvent.click(screen.getByRole("button", { name: "Schließen" }));
    expect(screen.queryByRole("dialog")).toBeNull();
  } finally {
    finishCatalogue(["Current course"]);
    stop();
    client.clear();
  }
});

it("preserves the draft when a reload fails with a cached snapshot", async () => {
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Planung per JSON" }));
  expect(await screen.findByText(id)).toBeVisible();
  const editor = screen.getByLabelText("JSON-Datei bearbeiten");
  fireEvent.change(editor, { target: { value: "draft" } });
  api.readPlanningRecord.mockRejectedValueOnce(new Error("offline"));
  fireEvent.click(
    screen.getByRole("button", { name: "Aktuellen Stand laden" }),
  );
  expect(
    await screen.findByText(/Die Änderungen konnten nicht übernommen werden/),
  ).toBeVisible();
  expect(editor).toHaveValue("draft");
});

it("keeps edits made while the current record is loading", async () => {
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Planung per JSON" }));
  expect(await screen.findByText(id)).toBeVisible();
  const editor = screen.getByLabelText("JSON-Datei bearbeiten");
  const reload = screen.getByRole("button", { name: "Aktuellen Stand laden" });
  api.readPlanningRecord.mockResolvedValueOnce({
    kind: "job",
    data: {
      job_id: id,
      version: 42,
      assignment_id: null,
      can_edit_compensation: false,
      can_edit_gross: false,
      fields: { title: "Excel" },
    },
  });
  fireEvent.click(reload);
  fireEvent.change(editor, { target: { value: "new draft" } });
  expect(await screen.findByText("42")).toBeVisible();
  expect(editor).toHaveValue("new draft");
});

it("refuses a JSON change targeting a different assignment", async () => {
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Planung per JSON" }));
  expect(await screen.findByText(id)).toBeVisible();
  expect(
    screen.getByRole("button", { name: "JSON-Schema herunterladen" }),
  ).toBeVisible();
  fireEvent.change(screen.getByLabelText("JSON-Datei bearbeiten"), {
    target: { value: JSON.stringify(planningExample("job")) },
  });
  fireEvent.click(
    screen.getByRole("button", { name: "Änderungen übernehmen" }),
  );
  expect(
    await screen.findByText(
      "Die Datei gehört zu einem anderen Datensatz oder Kalender.",
    ),
  ).toBeVisible();
  expect(api.applyPlanningRecord).not.toHaveBeenCalled();
});

it("uses an existing assignment ID from an edit file opened on the job board", async () => {
  mount(false, true);
  fireEvent.click(screen.getByRole("button", { name: "Planung per JSON" }));
  fireEvent.change(screen.getByLabelText("JSON-Datei bearbeiten"), {
    target: {
      value: JSON.stringify(planningExample("job", { id, revision: 3 })),
    },
  });
  fireEvent.click(
    screen.getByRole("button", { name: "Änderungen übernehmen" }),
  );
  expect(
    await screen.findByRole("link", { name: "Auftrag ansehen" }),
  ).toHaveAttribute("href", `/jobs/${id}`);
  expect(api.readPlanningRecord).not.toHaveBeenCalled();
});

it("calculates a confirmed flat fee from the permitted share and saves only the amount", async () => {
  api.readPlanningRecord.mockResolvedValueOnce({
    kind: "job",
    data: {
      job_id: id,
      version: 3,
      assignment_id: "32561f3d-af00-4779-bbef-ba75504d263b",
      can_edit_compensation: true,
      can_edit_gross: false,
      compensation_cap: { amount: 4000, total_amount: 4000, currency: "EUR" },
      fields: {
        title: "Excel",
        amount: 80,
        total_amount: 80,
        gross_amount: 160,
        gross_total_amount: 160,
        rate_unit: "fixed_total",
        status: "filled",
      },
    },
  });
  mount(true);
  fireEvent.click(screen.getByRole("button", { name: "Auftrag bearbeiten" }));
  fireEvent.change(await screen.findByLabelText("Honorar berechnen"), {
    target: { value: "percentage" },
  });
  fireEvent.change(screen.getByLabelText("Dozierendenanteil (%)"), {
    target: { value: "62.5" },
  });
  expect(screen.getByLabelText("Honorar gesamt")).toHaveValue(2500);
  fireEvent.click(
    screen.getByRole("button", { name: "Änderungen übernehmen" }),
  );
  await waitFor(() =>
    expect(api.applyPlanningRecord).toHaveBeenCalledWith(
      session,
      expect.objectContaining({ changes: { total_amount: 2500 } }),
      expect.any(String),
    ),
  );
});

it("gates the platform JSON link on canManagePlatform and maps record_size and 22023 errors", async () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const { rerender } = render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <RecordPlanningTool session={session} kind="job" id={id} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "Planung per JSON" }));
  await screen.findByText(id);
  expect(
    screen.queryByRole("link", { name: /JSON-Import und -Export/i }),
  ).toBeNull();

  rerender(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <RecordPlanningTool
          session={session}
          kind="job"
          id={id}
          canManagePlatform
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(
    screen.getByRole("link", { name: /JSON-Import und -Export/i }),
  ).toHaveAttribute("href", `/admin/platform/json?kind=job&id=${id}`);

  api.applyPlanningRecord.mockRejectedValueOnce({ code: "22023" });
  fireEvent.change(screen.getByLabelText("JSON-Datei bearbeiten"), {
    target: {
      value: JSON.stringify(planningExample("job", { id, revision: 3 })),
    },
  });
  fireEvent.click(
    screen.getByRole("button", { name: "Änderungen übernehmen" }),
  );
  expect(
    await screen.findByText(
      "Die Datei passt nicht zum Schema. Prüfe die hervorgehobene Angabe.",
    ),
  ).toBeVisible();

  const fileInput = screen.getByLabelText("JSON-Datei auswählen");
  const oversized = new File([new Uint8Array(1024 * 1024 + 1)], "big.json", {
    type: "application/json",
  });
  fireEvent.change(fileInput, { target: { files: [oversized] } });
  expect(
    await screen.findByText("Die JSON-Datei ist leer oder größer als 1 MiB."),
  ).toBeVisible();
});
