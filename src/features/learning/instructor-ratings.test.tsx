import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { InstructorRatings } from "./instructor-ratings";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));

const company = "988c2442-24e5-4db4-b19a-870e1da89ac2";
const otherCompany = "84556929-d0a8-4387-86f4-12c5419818c4";
const scored = {
  lecturer_id: "ef67dd2e-eb97-40f1-81f4-dcb6ef7ef28a",
  lecturer_name: "Fictional instructor A",
  average_score: 4.25,
  rating_count: 4,
};
const unrated = {
  lecturer_id: "acbbd476-8f8b-4cc8-9e5d-19dea2550be2",
  lecturer_name: "Fictional instructor B",
  average_score: null,
  rating_count: 0,
};

function provider() {
  const client = new QueryClient();
  return (organisationId: string) => (
    <QueryClientProvider client={client}>
      <InstructorRatings
        actor="fictional-actor"
        organisationId={organisationId}
      />
    </QueryClientProvider>
  );
}

beforeEach(async () => {
  rpc.mockReset();
  await i18n.changeLanguage("en");
});
afterEach(cleanup);

it("displays the scoped average, count and a distinct unrated state", async () => {
  rpc.mockReturnValue({
    abortSignal: async () => ({ data: [scored, unrated], error: null }),
  });
  render(provider()(company));
  const report = screen.getByRole("region", {
    name: "Ratings from completed courses",
  });
  expect(await within(report).findByText(scored.lecturer_name)).toBeVisible();
  expect(within(report).getByText("Good rating")).toBeVisible();
  expect(within(report).getByText("4.25 out of 5 · 4 ratings")).toBeVisible();
  expect(within(report).getByText("No ratings")).toBeVisible();
  expect(rpc).toHaveBeenCalledWith("course_instructor_rating_overview", {
    p_organisation_id: company,
  });
});

it("discards a delayed response for the previously selected company", async () => {
  let settlePrevious: (result: {
    data: unknown;
    error: null;
  }) => void = () => {};
  const previous = new Promise((resolve) => {
    settlePrevious = resolve;
  });
  let previousSignal: AbortSignal | undefined;
  rpc.mockImplementation((_, { p_organisation_id }) => ({
    abortSignal: (signal: AbortSignal) => {
      if (p_organisation_id === company) {
        previousSignal = signal;
        return previous;
      }
      return Promise.resolve({ data: [], error: null });
    },
  }));
  const report = provider();
  const ui = render(report(company));
  expect(rpc).toHaveBeenCalledWith("course_instructor_rating_overview", {
    p_organisation_id: company,
  });
  ui.rerender(report(otherCompany));
  expect(
    await screen.findByText(/no instructors from completed courses/),
  ).toBeVisible();
  expect(previousSignal?.aborted).toBe(true);

  await act(async () => settlePrevious({ data: [scored], error: null }));
  expect(screen.queryByText(scored.lecturer_name)).toBeNull();
  expect(rpc).toHaveBeenLastCalledWith("course_instructor_rating_overview", {
    p_organisation_id: otherCompany,
  });
});

it("explains when Premium ratings are unavailable without showing stale company data", async () => {
  rpc.mockReturnValue({
    abortSignal: async () => ({ data: null, error: { code: "42501" } }),
  });
  render(provider()(company));
  expect(
    await screen.findByText(
      "Premium LMS ratings are unavailable for this selection.",
    ),
  ).toBeVisible();
  expect(screen.queryByText(scored.lecturer_name)).toBeNull();
});
