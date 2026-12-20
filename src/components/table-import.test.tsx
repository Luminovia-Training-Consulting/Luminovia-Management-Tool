/** Exercise import receipts, session recovery and literal workbook exports. */
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { readSpreadsheetXlsx } from "../features/learning/attendance-xlsx";
import { TableImport } from "./table-import";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ i18n: { language: "en" } }),
}));
vi.mock("../lib/online", () => ({ useOnline: () => true }));

const download = vi.hoisted(() => vi.fn<(blob: Blob, name: string) => void>());
vi.mock("../lib/blob-download", () => ({ saveBlob: download }));

const auth = vi.hoisted(() => ({ getSession: vi.fn() }));
const session = {
  user: { id: "fictional-importer" },
  access_token: "fixture-token",
};
vi.mock("../features/auth/auth-context", () => ({
  useAuth: () => ({ session }),
}));
vi.mock("../lib/supabase", () => ({ db: () => ({ auth }) }));

beforeEach(() => {
  download.mockClear();
  auth.getSession
    .mockReset()
    .mockResolvedValue({ data: { session }, error: null });
});

afterEach(cleanup);

function selectCsv(text: string, name = "test.csv") {
  const bytes = new TextEncoder().encode(text);
  const file = new File([bytes], name);
  Object.defineProperty(file, "arrayBuffer", {
    value: async () => bytes.buffer,
  });
  fireEvent.change(screen.getByLabelText("CSV, XLSX or JSON file"), {
    target: { files: [file] },
  });
}

it("round-trips literal table cells through JSON and rejects unknown columns before saving", async () => {
  const save = vi.fn(async () => undefined);
  render(
    <TableImport
      label="Import"
      filename="test"
      columns={["name", "note"]}
      example={["Example", ""]}
      parse={(row) => row}
      save={save}
      refresh={async () => undefined}
    />,
  );
  fireEvent.click(screen.getByText("Import"));
  selectCsv("name,note\n001,+490123");
  fireEvent.click(
    await screen.findByRole("button", { name: "Export pending rows as JSON" }),
  );
  await waitFor(() => expect(download).toHaveBeenCalledOnce());
  const json = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reject;
    reader.readAsText(download.mock.calls[0][0]);
  });
  expect(JSON.parse(json)).toEqual([{ name: "001", note: "+490123" }]);
  selectCsv('[{"name":"a","note":"","extra":"privateValue"}]', "bad.json");
  expect(await screen.findByText("JSON_COLUMNS")).toBeVisible();
  expect(screen.queryByText(/privateValue/)).toBeNull();
  selectCsv(json, "data.json");
  fireEvent.click(
    await screen.findByRole("button", { name: "Create 1 records" }),
  );
  await waitFor(() =>
    expect(save).toHaveBeenCalledWith(
      { name: "001", note: "+490123" },
      expect.any(String),
      session.access_token,
    ),
  );
});

it("previews semicolon CSV and stops on a failed row without submitting later rows", async () => {
  let loseResponse = true;
  const save = vi.fn<(name: string, key: string) => Promise<void>>(
    async (name) => {
      if (name === "Second" && loseResponse) {
        loseResponse = false;
        throw new Error("response lost");
      }
    },
  );
  const refresh = vi.fn(async () => undefined);
  render(
    <TableImport
      label="Import"
      filename="records"
      columns={["name", "note"]}
      example={["Example", ""]}
      parse={({ name }) => name}
      save={save}
      refresh={refresh}
    />,
  );
  fireEvent.click(screen.getByText("Import"));
  selectCsv('name;note\r\n"First; name";\r\nSecond;\r\nThird;');
  const confirm = await screen.findByRole("button", {
    name: "Create 3 records",
  });
  expect(screen.getByText(/2: First; name/)).toBeInTheDocument();
  expect(save).not.toHaveBeenCalled();
  fireEvent.click(confirm);
  await screen.findByText(/1 confirmed. Row 3 could not be confirmed/);
  expect(screen.getByText("Saved")).toBeVisible();
  expect(screen.getByText("Unconfirmed")).toBeVisible();
  expect(save.mock.calls.map(([name]) => name)).toEqual([
    "First; name",
    "Second",
  ]);
  expect(refresh).toHaveBeenCalledOnce();

  fireEvent.click(screen.getByRole("button", { name: "Retry pending rows" }));
  await screen.findByText("Created 3 records.");
  expect(save.mock.calls.map(([name]) => name)).toEqual([
    "First; name",
    "Second",
    "Second",
    "Third",
  ]);
  expect(save.mock.calls[2][1]).toBe(save.mock.calls[1][1]);
  expect(save.mock.calls[3][1]).not.toBe(save.mock.calls[2][1]);
  expect(screen.getAllByText("Saved")).toHaveLength(3);
});

it("rejects the whole file before confirmation if a data row has the wrong shape", async () => {
  const saveBatch = vi.fn(async () => ({ created: 1, skipped: 0 }));
  render(
    <TableImport
      label="Import"
      filename="records"
      columns={["name", "note"]}
      example={["Example", ""]}
      parse={({ name }) => name}
      saveBatch={saveBatch}
      refresh={async () => undefined}
    />,
  );
  fireEvent.click(screen.getByText("Import"));
  selectCsv("name,note\nFirst,\nSecond");
  await screen.findByText("Check the file format and row 3.");
  expect(screen.queryByRole("button", { name: /create.*records/i })).toBeNull();
  expect(saveBatch).not.toHaveBeenCalled();
});

it("corrects rejected rows in place and never resubmits an already confirmed row", async () => {
  const save = vi.fn<(name: string, key: string) => Promise<void>>(
    async (name) => {
      if (name === "Rejected") throw { code: "22023" };
    },
  );
  render(
    <TableImport
      label="Import"
      filename="records"
      columns={["name"]}
      example={["Example"]}
      parse={({ name }) => {
        if (name === "Invalid") throw new Error("invalid");
        return name;
      }}
      save={save}
      refresh={async () => undefined}
    />,
  );
  fireEvent.click(screen.getByText("Import"));
  selectCsv("name\nFirst\nRejected\nInvalid");
  const confirm = await screen.findByRole("button", {
    name: "Create 3 records",
  });
  expect(confirm).toBeDisabled();
  expect(screen.getByRole("region", { name: "Preview" })).toBeVisible();
  expect(screen.getByRole("group", { name: "Correct row 4" })).toBeVisible();
  fireEvent.click(screen.getByText("Correct row 4"));
  fireEvent.click(screen.getByRole("button", { name: "Go to invalid row 4" }));
  expect(screen.getByLabelText("name")).toHaveFocus();
  fireEvent.change(screen.getByLabelText("name"), {
    target: { value: "Third" },
  });
  fireEvent.click(confirm);
  await screen.findByText(/1 confirmed. Row 3 could not be confirmed/);
  fireEvent.click(screen.getByText("Correct row 3"));
  const input = screen
    .getAllByLabelText("name")
    .find((item) => (item as HTMLInputElement).value === "Rejected")!;
  fireEvent.change(input, { target: { value: "Second" } });
  fireEvent.click(screen.getByRole("button", { name: "Retry pending rows" }));
  await screen.findByText("Created 3 records.");
  expect(save.mock.calls.map(([name]) => name)).toEqual([
    "First",
    "Rejected",
    "Second",
    "Third",
  ]);
  expect(save.mock.calls[1][1]).not.toBe(save.mock.calls[2][1]);
});

it.each(["navigation", "account change"])(
  "stops a pending import after %s",
  async (exit) => {
    let releaseFirst!: () => void;
    const first = new Promise<void>((resolve) => {
      releaseFirst = resolve;
    });
    const save = vi.fn(async () => first);
    const refresh = vi.fn(async () => undefined);
    const view = render(
      <TableImport
        label="Import"
        filename="records"
        columns={["name"]}
        example={["Example"]}
        parse={({ name }) => name}
        save={save}
        refresh={refresh}
      />,
    );
    fireEvent.click(screen.getByText("Import"));
    selectCsv("name\nFirst\nSecond");
    fireEvent.click(
      await screen.findByRole("button", { name: "Create 2 records" }),
    );
    await waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(screen.getByRole("status")).toHaveTextContent(
      "Import · 0 of 2 confirmed",
    );
    if (exit === "navigation") view.unmount();
    else
      auth.getSession.mockResolvedValue({
        data: {
          session: { ...session, user: { id: "another-fictional-account" } },
        },
        error: null,
      });
    await act(async () => releaseFirst());
    if (exit === "account change") {
      expect(await screen.findByText(/The session changed/)).toBeVisible();
    }
    expect(save).toHaveBeenCalledOnce();
    expect(refresh).not.toHaveBeenCalled();
  },
);

function interruptSessionRead() {
  auth.getSession.mockResolvedValue({
    data: { session: null },
    error: new Error("Temporary session lookup failure"),
  });
}

it("retains the original row key through an uncertain write and unavailable Auth", async () => {
  const save = vi
    .fn<(name: string, key: string, accessToken: string) => Promise<void>>()
    .mockResolvedValueOnce(undefined)
    .mockImplementationOnce(async () => {
      interruptSessionRead();
      throw new Error("Response lost");
    })
    .mockResolvedValue(undefined);
  const refresh = vi.fn(async () => undefined);
  render(
    <TableImport
      label="Import"
      filename="records"
      columns={["name"]}
      example={["Example"]}
      parse={({ name }) => name}
      save={save}
      refresh={refresh}
    />,
  );
  fireEvent.click(screen.getByText("Import"));
  selectCsv("name\nFirst\nSecond\nThird");
  fireEvent.click(
    await screen.findByRole("button", { name: "Create 3 records" }),
  );
  await screen.findByText(/The session could not be verified/);
  expect(screen.getByText("Saved")).toBeVisible();
  expect(screen.getByText("Unconfirmed")).toBeVisible();
  expect(save).toHaveBeenCalledTimes(2);
  expect(refresh).not.toHaveBeenCalled();

  const retry = screen.getByRole("button", { name: "Retry pending rows" });
  fireEvent.click(retry);
  await waitFor(() => expect(retry).toBeEnabled());
  expect(save).toHaveBeenCalledTimes(2);
  expect(refresh).not.toHaveBeenCalled();

  auth.getSession.mockResolvedValue({ data: { session }, error: null });
  fireEvent.click(retry);
  await screen.findByText("Created 3 records.");
  expect(save.mock.calls.map(([name]) => name)).toEqual([
    "First",
    "Second",
    "Second",
    "Third",
  ]);
  expect(save.mock.calls[2]).toEqual(save.mock.calls[1]);
  expect(save.mock.calls[2][2]).toBe(session.access_token);
  expect(refresh).toHaveBeenCalledOnce();
});

it.each(["row", "batch"])(
  "does not replay a confirmed %s while rechecking the session",
  async (mode) => {
    const save = vi.fn(async () => interruptSessionRead());
    const saveBatch = vi.fn(async () => {
      interruptSessionRead();
      return { created: 1, skipped: 0 };
    });
    const refresh = vi.fn(async () => undefined);
    render(
      <TableImport
        label="Import"
        filename="records"
        columns={["name"]}
        example={["Example"]}
        parse={({ name }) => name}
        refresh={refresh}
        {...(mode === "row" ? { save } : { saveBatch })}
      />,
    );
    const write = mode === "row" ? save : saveBatch;
    fireEvent.click(screen.getByText("Import"));
    selectCsv("name\nFirst");
    fireEvent.click(
      await screen.findByRole("button", { name: "Create 1 records" }),
    );
    await screen.findByText(/The session could not be verified/);
    expect(write).toHaveBeenCalledOnce();
    expect(refresh).not.toHaveBeenCalled();
    auth.getSession.mockResolvedValue({ data: { session }, error: null });
    fireEvent.click(
      screen.getByRole("button", { name: "Verify import completion" }),
    );
    await screen.findByText(
      mode === "row"
        ? "Created 1 records."
        : "Created 1, skipped 0 existing records.",
    );
    expect(write).toHaveBeenCalledOnce();
    expect(refresh).toHaveBeenCalledOnce();
  },
);

it("exports only known unsaved rows and preserves a literal international phone number", async () => {
  const columns = ["name", "phone"];
  render(
    <TableImport
      label="Import"
      filename="contacts"
      columns={columns}
      example={["Example", ""]}
      parse={(row) => row}
      save={async () => {
        throw new Error("Response lost");
      }}
      refresh={async () => undefined}
    />,
  );
  fireEvent.click(screen.getByText("Import"));
  selectCsv("name,phone\nUnconfirmed,+49 30 555 0100\nUnsent,+49 30 555 0101");
  fireEvent.click(
    await screen.findByRole("button", { name: "Create 2 records" }),
  );
  await screen.findByText(/0 confirmed. Row 2 could not be confirmed/);
  fireEvent.click(
    screen.getByRole("button", { name: "Export unsaved rows as XLSX" }),
  );
  await waitFor(() => expect(download).toHaveBeenCalledOnce());
  const [blob, name] = download.mock.calls[0];
  expect(name).toBe("contacts-pending.xlsx");
  const file = new File([blob], name);
  Object.defineProperty(file, "arrayBuffer", {
    value: () =>
      new Promise<ArrayBuffer>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(reader.result as ArrayBuffer);
        reader.onerror = () => reject(reader.error);
        reader.readAsArrayBuffer(file);
      }),
  });
  await expect(readSpreadsheetXlsx(file, columns)).resolves.toEqual([
    { rowNumber: 2, columns: ["Unsent", "+49 30 555 0101"] },
  ]);
});
