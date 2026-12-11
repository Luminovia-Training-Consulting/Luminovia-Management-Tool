import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import {
  courseJsonLecturerCandidateScope,
  courseJsonLecturerCandidatesQuery,
} from "./course-json-lecturer-candidates";
import { CourseJsonLecturerPicker } from "./course-json-lecturer-picker";
import "./course-json-transfer-i18n";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));
vi.mock("../../lib/queries", () => ({
  permissionsQuery: (id: string) => ({
    queryKey: ["permissions", id],
    queryFn: async () => ["organisations.manage"],
  }),
}));
vi.mock("../auth/mutation-session", () => ({
  checkedMutationSession: async (_actor: string, session: Session) => ({
    client: { rpc },
    session,
  }),
}));
afterEach(() => {
  cleanup();
  rpc.mockReset();
});

const lecturer = {
  id: "12345678-1234-4234-8234-123456789000",
  display_name: "Élias %_ Trainer",
};
const first = "11111111-1111-4111-8111-111111111111";
const second = "22222222-2222-4222-8222-222222222222";
const third = "33333333-3333-4333-8333-333333333333";

function response() {
  const result = Promise.resolve({ data: [lecturer], error: null });
  return { abortSignal: vi.fn(() => result) };
}

it("offers an existing account when the company roster is empty and explicitly links it before applying", async () => {
  await i18n.changeLanguage("en");
  const setHeader = vi.fn(async () => ({ error: null }));
  rpc.mockImplementation(
    (name: string, params: { p_roster_organisation_ids?: string[] }) => {
      if (name === "set_company_lecturer") return { setHeader };
      if (params.p_roster_organisation_ids?.length)
        return { abortSignal: vi.fn(async () => ({ data: [], error: null })) };
      return response();
    },
  );
  const client = new QueryClient();
  const onSelect = vi.fn();
  render(
    <QueryClientProvider client={client}>
      <CourseJsonLecturerPicker
        id="empty-roster"
        actor="staff"
        rosterSession={
          { access_token: "fixture", user: { id: "staff" } } as Session
        }
        organisationIds={[first, second]}
        applyLabel="Apply account to selected files (54)"
        disabled={false}
        onSelect={onSelect}
      />
    </QueryClientProvider>,
  );
  expect(
    await screen.findByText(/There is no shared active lecturer account/),
  ).toBeVisible();
  fireEvent.click(
    await screen.findByRole("checkbox", {
      name: "Also search for accounts outside the company roster",
    }),
  );
  const option = await screen.findByRole("option", {
    name: lecturer.display_name,
  });
  fireEvent.change(option.closest("select")!, {
    target: { value: lecturer.id },
  });
  expect(onSelect).not.toHaveBeenCalled();
  fireEvent.click(
    screen.getByRole("button", {
      name: "Add to company roster and apply account",
    }),
  );
  await waitFor(() =>
    expect(onSelect).toHaveBeenCalledWith({
      account_id: lecturer.id,
      display_name: lecturer.display_name,
    }),
  );
  for (const id of [first, second])
    expect(rpc).toHaveBeenCalledWith("set_company_lecturer", {
      p_organisation_id: id,
      p_lecturer_id: lecturer.id,
      p_remove: false,
    });
  expect(setHeader).toHaveBeenCalledTimes(2);
});

it("reads one reviewed candidate projection for a mixed group and confirms the ID and name", async () => {
  await i18n.changeLanguage("en");
  rpc.mockImplementation(response);
  const client = new QueryClient();
  const onSelect = vi.fn();
  render(
    <QueryClientProvider client={client}>
      <CourseJsonLecturerPicker
        id="group"
        actor="staff"
        organisationIds={[second, first, second]}
        marketplaceOrganisationIds={[third]}
        disabled={false}
        applyLabel="Apply account"
        onSelect={onSelect}
      />
    </QueryClientProvider>,
  );
  const option = await screen.findByRole("option", {
    name: lecturer.display_name,
  });
  expect(rpc).toHaveBeenCalledExactlyOnceWith(
    "course_json_lecturer_candidates",
    {
      p_roster_organisation_ids: [first, second],
      p_marketplace_organisation_ids: [third],
      p_search: "",
      p_limit: 30,
    },
  );
  fireEvent.change(option.closest("select")!, {
    target: { value: lecturer.id },
  });
  fireEvent.click(screen.getByRole("button", { name: "Apply account" }));
  expect(onSelect).toHaveBeenCalledExactlyOnceWith({
    account_id: lecturer.id,
    display_name: lecturer.display_name,
  });
});

it("cancels obsolete lookups and only starts the filtered request after internal search settles", async () => {
  await i18n.changeLanguage("en");
  const signals: AbortSignal[] = [];
  rpc
    .mockImplementationOnce(() => ({
      abortSignal: (signal: AbortSignal) => {
        signals.push(signal);
        return new Promise(() => {});
      },
    }))
    .mockImplementation(response);
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <CourseJsonLecturerPicker
        id="row"
        actor="staff"
        organisationIds={[first]}
        disabled={false}
        onSelect={vi.fn()}
      />
    </QueryClientProvider>,
  );
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(1));
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "  Élias %_  " },
  });
  expect(signals[0].aborted).toBe(true);
  expect(rpc).toHaveBeenCalledTimes(1);
  expect(screen.getByRole("combobox")).toBeDisabled();
  expect(
    await screen.findByRole("option", { name: lecturer.display_name }),
  ).toBeVisible();
  expect(rpc).toHaveBeenLastCalledWith(
    "course_json_lecturer_candidates",
    expect.objectContaining({ p_search: "Élias %_" }),
  );
});

it("limits roster and marketplace invalidation to their affected actor and destination", async () => {
  rpc.mockImplementation(response);
  const client = new QueryClient();
  const reviewed = courseJsonLecturerCandidatesQuery(
    "staff",
    [first],
    [second],
    "",
  );
  const unrelated = courseJsonLecturerCandidatesQuery(
    "staff",
    [third],
    [first],
    "",
  );
  const otherActor = courseJsonLecturerCandidatesQuery(
    "other",
    [first],
    [second],
    "",
  );
  await Promise.all(
    [reviewed, unrelated, otherActor].map((query) => client.fetchQuery(query)),
  );
  await client.invalidateQueries(
    courseJsonLecturerCandidateScope("staff", first, "roster"),
  );
  expect(client.getQueryState(reviewed.queryKey)?.isInvalidated).toBe(true);
  expect(client.getQueryState(unrelated.queryKey)?.isInvalidated).toBe(false);
  expect(client.getQueryState(otherActor.queryKey)?.isInvalidated).toBe(false);
  await client.invalidateQueries(
    courseJsonLecturerCandidateScope("staff", first, "marketplace"),
  );
  expect(client.getQueryState(unrelated.queryKey)?.isInvalidated).toBe(true);
});
