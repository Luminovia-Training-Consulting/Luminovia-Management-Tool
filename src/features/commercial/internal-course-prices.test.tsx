import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import type { CourseRun } from "../operations/data";
import { InternalCoursePriceImport } from "./internal-course-prices";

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
  render(
    <QueryClientProvider client={queryClient}>
      <InternalCoursePriceImport actor="lecturer" rows={[{ job, run }]} />
    </QueryClientProvider>,
  );
  const pricePeriods = screen.getByLabelText("Preiszeiträume als JSON");
  fireEvent.change(pricePeriods, {
    target: {
      value: JSON.stringify([
        { from: "2027-01-01", through: "2027-01-31", amount: 4750 },
        { from: "2027-02-01", through: "2027-02-28", amount: 5250 },
      ]),
    },
  });
  fireEvent.click(screen.getByText("Kundenpreise für 1 Aufträge speichern"));
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledExactlyOnceWith("save_internal_course_prices", {
      p_prices: [{ job_id: "job", expected: null, amount: 5250 }],
    }),
  );
});
