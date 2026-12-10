/** Exercises complete, session-bound course detail in the staff finance downloads. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { LecturerFinanceExport } from "./lecturer-finance-export";
import type {
  StaffLecturerFinanceAssignmentPage,
  StaffLecturerFinanceReport,
} from "./lecturer-finance-schema";

const { rpc, getSession, saveBlob, setHeader } = vi.hoisted(() => ({
  rpc: vi.fn(),
  getSession: vi.fn(),
  saveBlob: vi.fn(),
  setHeader: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc, auth: { getSession } }),
}));
vi.mock("../../lib/blob-download", () => ({ saveBlob }));

const actor = "21d62545-1673-41e8-bab9-15a7957ddb73";
const sessionId = "a0c272fc-4707-4ee0-bc6d-c46b169aa388";
const session = {
  user: { id: actor },
  access_token: `fixture.${btoa(JSON.stringify({ session_id: sessionId, aal: "aal1" }))}.token`,
};
const lecturer = {
  id: "fc81e80f-10ff-4a55-81ba-832903e495d2",
  display_name: "Fictional lecturer",
};
const period = { from: "2027-01-01", through: "2027-12-31" };
const totals = {
  assignments: 0,
  sessions: 1,
  teaching_minutes: 90,
  currencies: [],
};
const report: StaffLecturerFinanceReport = {
  lecturer,
  time_zone: "Europe/Berlin",
  can_gross: true,
  totals,
  months: [{ ...totals, month: "2027-01-01" }],
};
const first: StaffLecturerFinanceAssignmentPage = {
  items: [
    {
      claim_id: "8cfbe4b9-770f-41ed-b339-86bfb558451e",
      job_id: null,
      title: "=Example course",
      starts_at: "2026-12-29T08:00:00+00:00",
      ends_at: "2027-01-03T11:00:00+00:00",
      sessions: 1,
      teaching_minutes: 90,
      state: "in_progress",
      currency: "EUR",
      confirmed_fee: "270.25",
      gross: "390.25",
      platform: "120.00",
      company_internal: false,
      fee_in_period: false,
    },
  ],
  next_cursor: {
    at: "2027-01-03T09:30:00+00:00",
    claim_id: "8cfbe4b9-770f-41ed-b339-86bfb558451e",
  },
  summary: {
    assignments: 2,
    upcoming: 1,
    in_progress: 1,
    completed: 0,
    currencies: [
      {
        currency: "EUR",
        confirmed_fee: "370.25",
        gross: "590.25",
        platform: "220.00",
        missing_gross: 0,
      },
    ],
  },
};
const last: StaffLecturerFinanceAssignmentPage = {
  items: [
    {
      ...first.items[0],
      claim_id: "2382a12e-82db-4eef-8b5a-1dcc78392947",
      title: "Fictional later course",
      starts_at: "2027-03-01T09:00:00+00:00",
      ends_at: "2027-03-01T10:00:00+00:00",
      teaching_minutes: 60,
      state: "upcoming",
      confirmed_fee: "100.00",
      gross: "200.00",
      platform: "100.00",
      fee_in_period: true,
    },
  ],
  next_cursor: null,
  summary: null,
};

function open(allowGross: boolean) {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <LecturerFinanceExport
        actor={actor}
        boundary={`${sessionId}:aal1`}
        lecturer={lecturer.id}
        period={period}
        allowGross={allowGross}
      />
    </QueryClientProvider>,
  );
}

async function readFile() {
  await waitFor(() => expect(saveBlob).toHaveBeenCalledOnce());
  const blob: Blob = saveBlob.mock.calls[0][0];
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reject;
    reader.readAsText(blob);
  });
}

function respondWithDetails({
  lastPage = last,
  revokeOnLastPage,
}: {
  lastPage?: StaffLecturerFinanceAssignmentPage;
  revokeOnLastPage?: "gross" | "finance";
} = {}) {
  let revoked = false;
  // A grant can change without altering the authenticated session. The last
  // page can have been authorised just before the broader finance grant ends.
  function read(name: string, laterPage: boolean) {
    if (name === "staff_lecturer_finance_report") {
      if (revoked && revokeOnLastPage === "finance")
        return { data: null, error: { code: "42501" }, status: 403 };
      return {
        data: { ...report, can_gross: !revoked },
        error: null,
        status: 200,
      };
    }
    if (!laterPage) return { data: first, error: null, status: 200 };
    revoked = revokeOnLastPage !== undefined;
    return {
      data:
        revokeOnLastPage === "gross"
          ? {
              ...lastPage,
              items: lastPage.items.map((row) => ({
                ...row,
                gross: null,
                platform: null,
              })),
            }
          : lastPage,
      error: null,
      status: 200,
    };
  }
  rpc.mockImplementation(
    (name: string, args: { p_after_claim_id?: string }) => ({
      setHeader: (...header: unknown[]) => {
        setHeader(...header);
        return {
          abortSignal: () =>
            Promise.resolve(read(name, Boolean(args.p_after_claim_id))),
        };
      },
    }),
  );
}

beforeEach(async () => {
  vi.resetAllMocks();
  await i18n.changeLanguage("en");
  getSession.mockResolvedValue({ data: { session }, error: null });
  respondWithDetails();
});

afterEach(cleanup);

it("reads all pages with the verified bearer and exports safe named rows with original decimals", async () => {
  open(true);
  await userEvent.click(screen.getByRole("button", { name: "Download CSV" }));
  const csv = await readFile();
  expect(csv).toContain('"luminovia.lecturer-finance/2"');
  expect(csv.match(/"assignment"/g)).toHaveLength(2);
  expect(csv).toContain(`"'${first.items[0].title}"`);
  expect(csv).toContain('"390.25"');
  expect(csv).toContain(last.items[0].title);
  expect(csv).toContain('"100.00"');
  expect(rpc).toHaveBeenNthCalledWith(2, "staff_lecturer_finance_assignments", {
    p_lecturer_id: lecturer.id,
    p_from: period.from,
    p_until: period.through,
    p_after_at: first.next_cursor?.at,
    p_after_claim_id: first.next_cursor?.claim_id,
  });
  expect(rpc).toHaveBeenLastCalledWith("staff_lecturer_finance_report", {
    p_lecturer_id: lecturer.id,
    p_from: period.from,
    p_until: period.through,
  });
  expect(getSession).toHaveBeenCalledTimes(2);
  expect(setHeader.mock.calls).toEqual(
    Array(3).fill(["Authorization", `Bearer ${session.access_token}`]),
  );
});

it("preserves every named course in JSON and redacts gross from item and currency projections", async () => {
  open(false);
  await userEvent.click(screen.getByRole("button", { name: "Download JSON" }));
  const exported = JSON.parse(await readFile());
  expect(exported).toMatchObject({
    schema_version: "luminovia.lecturer-finance/2",
    period,
    report: { lecturer, can_gross: false },
    assignments: {
      items: [...first.items, ...last.items].map((item) => ({
        ...item,
        gross: null,
        platform: null,
      })),
      summary: {
        assignments: 2,
        currencies: [
          {
            confirmed_fee: "370.25",
            gross: null,
            platform: null,
            missing_gross: null,
          },
        ],
      },
    },
  });
});

it("reports a changed course selection instead of releasing an incomplete file", async () => {
  respondWithDetails({ lastPage: { ...last, items: [] } });
  open(true);
  await userEvent.click(screen.getByRole("button", { name: "Download CSV" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "The export could not be created.",
  );
  expect(saveBlob).not.toHaveBeenCalled();
  expect(getSession).toHaveBeenCalledOnce();
});

it("applies the gross grant checked after pagination to all courses and their summary", async () => {
  respondWithDetails({ revokeOnLastPage: "gross" });
  open(true);
  await userEvent.click(screen.getByRole("button", { name: "Download JSON" }));
  const { report, assignments } = JSON.parse(await readFile());
  expect(report.can_gross).toBe(false);
  expect(assignments.items).toMatchObject([
    { title: first.items[0].title, gross: null, platform: null },
    { title: last.items[0].title, gross: null, platform: null },
  ]);
  expect(assignments.summary.currencies[0]).toMatchObject({
    gross: null,
    platform: null,
    missing_gross: null,
  });
});

it("does not release earlier pages when staff finance access expires before file creation", async () => {
  respondWithDetails({ revokeOnLastPage: "finance" });
  open(true);
  await userEvent.click(screen.getByRole("button", { name: "Download CSV" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "The export could not be created.",
  );
  expect(saveBlob).not.toHaveBeenCalled();
  expect(getSession).toHaveBeenCalledOnce();
});
