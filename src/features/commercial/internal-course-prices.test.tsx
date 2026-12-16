/** Internal course pricing tests use synthetic schedules and a controlled finance RPC. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import type { CourseRun } from "../operations/data";
import { InternalCoursePriceImport } from "./internal-course-prices";

afterEach(cleanup);

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));

it("uses the first local teaching day and saves only the matched internal course", async () => {
  await i18n.changeLanguage("de");
  rpc.mockResolvedValue({ data: 1, error: null });
  const job = {
    id: "job",
    title: "Testkurs",
    status: "filled",
    company_internal: true,
  };
  const dates: CourseRun["course_sessions"] = [
    {
      id: "a",
      starts_at: "2027-01-31T23:15:00Z",
      ends_at: "2027-02-01T04:15:00Z",
    },
  ];
  const run: CourseRun = {
    id: "run",
    template_id: "template",
    organisation_id: "company",
    time_zone: "Europe/Berlin",
    delivery_type: "online",
    venue: "",
    published: true,
    archived_at: null,
    course_sessions: dates,
  };
  const queryClient = new QueryClient();
  const affected = [
    ["claims", "lecturer", "job", "job"],
    ["finance", "lecturer", "earnings"],
    ["analytics", "lecturer", "staff"],
    ["lecturer-finance", "lecturer", "details"],
    ["finance-forecast", "lecturer"],
    ["internal-course-price", "lecturer", "job"],
  ];
  const unrelated = [
    ["claims", "lecturer", "job", "other-job"],
    ["lecturer-finance", "lecturer", "accounts", ""],
    ["internal-course-price", "lecturer", "other-job"],
    ["analytics", "other-actor", "staff"],
  ];
  for (const key of [...affected, ...unrelated])
    queryClient.setQueryData(key, "cached");
  render(
    <QueryClientProvider client={queryClient}>
      <InternalCoursePriceImport actor="lecturer" rows={[{ job, run }]} />
    </QueryClientProvider>,
  );
  expect(screen.queryByLabelText("Preiszeiträume als JSON")).toBeNull();
  fireEvent.click(screen.getByText("JSON einfügen"));
  const pricePeriods = screen.getByLabelText("Preiszeiträume als JSON");
  fireEvent.change(pricePeriods, {
    target: {
      value: JSON.stringify([
        { from: "2027-01-01", through: "2027-01-31", amount: 4750 },
        { from: "2027-02-01", through: "2027-02-28", amount: 5250 },
      ]),
    },
  });
  fireEvent.click(screen.getByText("Zeiträume im Formular eingeben"));
  expect(screen.queryByText("Preis für einen Auftrag speichern")).toBeNull();
  fireEvent.click(screen.getByText("JSON einfügen"));
  fireEvent.click(screen.getByText("Preis für einen Auftrag speichern"));
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledExactlyOnceWith("save_internal_course_prices", {
      p_prices: [{ job_id: "job", expected: null, amount: 5250 }],
    }),
  );
  for (const key of affected)
    expect(queryClient.getQueryState(key)?.isInvalidated).toBe(true);
  for (const key of unrelated)
    expect(queryClient.getQueryState(key)?.isInvalidated).toBe(false);
});

it("calculates a daily price, validates the instructor fee and saves the percentage split", async () => {
  await i18n.changeLanguage("en");
  rpc.mockReset();
  rpc.mockImplementation((name: string) =>
    Promise.resolve(
      name === "internal_course_price"
        ? { data: { amount: null, currency: "EUR" }, error: null }
        : { data: 1, error: null },
    ),
  );
  const { InternalCoursePrice } = await import("./internal-course-prices");
  const job = {
    id: "internal",
    time_zone: "Europe/Berlin",
    job_sessions: [
      { starts_at: "2027-02-01T08:00:00Z", ends_at: "2027-02-01T14:00:00Z" },
      { starts_at: "2027-02-02T08:00:00Z", ends_at: "2027-02-02T14:00:00Z" },
    ],
  } as unknown as import("../../lib/types").Job;
  render(
    <QueryClientProvider client={new QueryClient()}>
      <InternalCoursePrice actor="manager" job={job} />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("€0.00")).toBeVisible();
  fireEvent.change(screen.getByLabelText("Price basis"), {
    target: { value: "per_day" },
  });
  fireEvent.change(screen.getByLabelText("Price per unit"), {
    target: { value: "250" },
  });
  expect(screen.getByText("2 days · Total price €500.00")).toBeVisible();
  const save = screen.getByRole("button", { name: "Save price and fee" });
  const fee = screen.getByLabelText("Fee rate");
  fireEvent.change(fee, { target: { value: "500.01" } });
  expect(fee).toHaveAttribute("aria-invalid", "true");
  expect(screen.getByRole("alert")).toHaveTextContent(
    "The fee of €500.01 exceeds the total price of €500.00",
  );
  expect(screen.queryByText(/Platform share -/)).toBeNull();
  expect(save).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Fee basis"), {
    target: { value: "percentage" },
  });
  expect(fee).toHaveValue(null);
  expect(save).toBeDisabled();
  fireEvent.change(fee, { target: { value: "100.01" } });
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Enter a percentage from 0 to 100",
  );
  expect(save).toBeDisabled();
  fireEvent.change(fee, { target: { value: "0" } });
  expect(save).toBeEnabled();
  expect(
    screen.getByText("Instructor fee €0.00 · Platform share €500.00"),
  ).toBeVisible();
  fireEvent.change(screen.getByLabelText("Fee rate"), {
    target: { value: "35" },
  });
  expect(
    screen.getByText(/Instructor fee €175.00 · Platform share €325.00/),
  ).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Save price and fee" }));
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("save_internal_course_prices", {
      p_prices: [
        {
          job_id: "internal",
          expected: null,
          amount: 500,
          fee: { mode: "percentage", rate: 35, total: 175 },
          expected_fee: null,
          calculation: { mode: "per_day", rate: 250 },
        },
      ],
    }),
  );
});

it("applies customer prices entered in date and amount fields", async () => {
  rpc.mockReset();
  await i18n.changeLanguage("en");
  rpc.mockResolvedValue({ data: 1, error: null });
  const job = {
    id: "job",
    title: "Test course",
    status: "filled",
    company_internal: true,
  };
  const run: CourseRun = {
    id: "run",
    template_id: "template",
    organisation_id: "company",
    time_zone: "Europe/Berlin",
    delivery_type: "online",
    venue: "",
    published: true,
    archived_at: null,
    course_sessions: [
      {
        id: "a",
        starts_at: "2027-01-31T23:15:00Z",
        ends_at: "2027-02-01T04:15:00Z",
      },
    ],
  };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <InternalCoursePriceImport actor="lecturer" rows={[{ job, run }]} />
    </QueryClientProvider>,
  );
  fireEvent.change(screen.getByLabelText("From"), {
    target: { value: "2027-02-01" },
  });
  fireEvent.change(screen.getByLabelText("Through"), {
    target: { value: "2027-02-28" },
  });
  fireEvent.change(screen.getByLabelText("Customer price"), {
    target: { value: "5250" },
  });
  fireEvent.click(
    screen.getByRole("button", {
      name: "Save price for one assignment",
    }),
  );
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledExactlyOnceWith("save_internal_course_prices", {
      p_prices: [{ job_id: "job", expected: null, amount: 5250 }],
    }),
  );
});

it("rehydrates hourly breaks in chronological session order and saves them", async () => {
  await i18n.changeLanguage("en");
  rpc.mockReset();
  rpc.mockImplementation((name: string) =>
    Promise.resolve(
      name === "internal_course_price"
        ? {
            data: {
              amount: 500,
              currency: "EUR",
              calculation: {
                mode: "per_hour",
                rate: 100,
                breaks: [
                  { index: 0, start: "10:00", end: "10:30" },
                  { index: 0, start: "12:00", end: "12:30" },
                ],
              },
            },
            error: null,
          }
        : { data: 1, error: null },
    ),
  );
  const { InternalCoursePrice } = await import("./internal-course-prices");
  const job = {
    id: "internal",
    time_zone: "Europe/Berlin",
    job_sessions: [
      { starts_at: "2027-02-02T08:00:00Z", ends_at: "2027-02-02T14:00:00Z" },
      { starts_at: "2027-02-01T08:00:00Z", ends_at: "2027-02-01T14:00:00Z" },
    ],
  } as unknown as import("../../lib/types").Job;
  render(
    <QueryClientProvider client={new QueryClient()}>
      <InternalCoursePrice actor="manager" job={job} />
    </QueryClientProvider>,
  );
  expect(await screen.findByLabelText("Price basis")).toHaveValue("per_hour");
  expect(screen.getAllByLabelText("Break start")[0]).toHaveValue("10:00");
  expect(screen.getAllByLabelText("Break end")[1]).toHaveValue("12:30");
  expect(screen.getByText("11 hours · Total price €1,100.00")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Save price and fee" }));
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("save_internal_course_prices", {
      p_prices: [
        {
          job_id: "internal",
          expected: 500,
          amount: 1100,
          fee: { mode: "fixed_total", rate: 0, total: 0 },
          expected_fee: null,
          calculation: {
            mode: "per_hour",
            rate: 100,
            breaks: [
              { index: 0, start: "10:00", end: "10:30" },
              { index: 0, start: "12:00", end: "12:30" },
            ],
          },
        },
      ],
    }),
  );
});

it("applies the daily unit cap to a saved daily quantity", async () => {
  await i18n.changeLanguage("en");
  rpc.mockReset();
  rpc.mockImplementation((name: string) =>
    Promise.resolve(
      name === "internal_course_price"
        ? {
            data: {
              amount: 100,
              currency: "EUR",
              calculation: {
                mode: "per_teaching_unit",
                rate: 100,
                units: 8,
                max_units: 6,
              },
            },
            error: null,
          }
        : { data: 1, error: null },
    ),
  );
  const { InternalCoursePrice } = await import("./internal-course-prices");
  const job = {
    id: "internal",
    time_zone: "Europe/Berlin",
    job_sessions: [
      { starts_at: "2027-02-01T08:00:00Z", ends_at: "2027-02-01T14:00:00Z" },
      { starts_at: "2027-02-02T08:00:00Z", ends_at: "2027-02-02T14:00:00Z" },
    ],
  } as unknown as import("../../lib/types").Job;
  render(
    <QueryClientProvider client={new QueryClient()}>
      <InternalCoursePrice actor="manager" job={job} />
    </QueryClientProvider>,
  );
  expect(
    await screen.findByLabelText("Maximum units per day (optional)"),
  ).toHaveValue(6);
  expect(
    screen.getByText("12 teaching units · Total price €1,200.00"),
  ).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Save price and fee" }));
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("save_internal_course_prices", {
      p_prices: [
        {
          job_id: "internal",
          expected: 100,
          amount: 1200,
          fee: { mode: "fixed_total", rate: 0, total: 0 },
          expected_fee: null,
          calculation: {
            mode: "per_teaching_unit",
            rate: 100,
            units: 8,
            max_units: 6,
          },
        },
      ],
    }),
  );
});
