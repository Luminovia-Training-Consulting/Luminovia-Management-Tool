/** The company requests specific changes, and management decides the reviewed version. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { changeCasePageQuery } from "./api";
import {
  CompanyAssignmentChanges,
  CompanyAssignmentChangeLauncher,
  CompanyAssignmentChangeReview,
} from "./company-assignment-change";
import type { AssignmentChange, ChangeCandidate } from "./schema";

const rpc = vi.hoisted(() => ({
  query: vi.fn(),
  submitCompanyAssignmentChange: vi.fn(),
  decideCompanyAssignmentChange: vi.fn(),
}));
vi.mock("./company-assignment-change-api", () => rpc);
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: rpc.query }) }));
const { saveJson } = vi.hoisted(() => ({ saveJson: vi.fn() }));
vi.mock("../../lib/blob-download", () => ({ saveJson }));
const session = { user: { id: "company-manager" }, access_token: "fixture" };
vi.mock("../auth/auth-context", () => ({ useAuth: () => ({ session }) }));

const scheduled = {
  starts_at: "2030-10-10T08:00:00.012345Z",
  ends_at: "2030-10-10T10:00:00.123456Z",
};
const candidate: ChangeCandidate = {
  claim_id: "claim",
  title: "Fictional course",
  lecturer_name: "Example Lecturer",
  time_zone: "Europe/Berlin",
  can_price: false,
  customer_view: true,
  company_change_editable: true,
  company_source_version: 7,
  customer_price: {
    amount: 100,
    total_amount: 100,
    currency: "EUR",
    rate_unit: "fixed_total",
  },
  commissioned: true,
  schedule_editable: true,
  current: {
    claim_id: "claim",
    job_id: "job",
    course_run_id: "course",
    lecturer_id: "lecturer",
    title: "Fictional course",
    time_zone: "Europe/Berlin",
    delivery_type: "onsite",
    location: "Town Academy",
    scope: "Current scope",
    amount: null,
    total_amount: null,
    currency: null,
    rate_unit: null,
    terms: null,
    cancel: false,
    sessions: [scheduled],
  },
};
const change: AssignmentChange = {
  id: "request",
  claim_id: "claim",
  requester_id: "client",
  lecturer_id: "lecturer",
  status: "submitted",
  version: 3,
  reason: "Changed rooms",
  original: candidate.current,
  proposed: { ...candidate.current, location: "Room 2" },
  can_price: false,
  review_mode: "management",
  can_review: true,
  can_approve: true,
  can_edit: false,
  can_submit: false,
  can_respond: false,
  can_apply: false,
  can_withdraw: false,
  manager_approved: false,
  lecturer_approved: false,
  created_at: "2026-12-09T08:00:00Z",
  updated_at: "2026-12-09T08:00:00Z",
  applied_at: null,
  events: [],
};

function mount(children: ReactNode) {
  const queryClient = new QueryClient();
  render(
    <QueryClientProvider client={queryClient}>
      <MemoryRouter>{children}</MemoryRouter>
    </QueryClientProvider>,
  );
  return queryClient;
}

beforeEach(async () => {
  await i18n.changeLanguage("en");
  vi.resetAllMocks();
});
afterEach(cleanup);

it("submits only the checked changes with a reason and retries the same request", async () => {
  rpc.submitCompanyAssignmentChange
    .mockRejectedValueOnce(new Error("network"))
    .mockResolvedValueOnce("server-result");
  mount(<CompanyAssignmentChangeLauncher candidates={[candidate]} />);
  fireEvent.click(
    screen.getByRole("button", { name: "Request an assignment change" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  const submit = dialog.getByRole("button", { name: "Submit request" });
  fireEvent.click(submit);
  expect(
    dialog.getByText("Enter a reason of at least five characters."),
  ).toBeVisible();
  expect(dialog.getByRole("textbox", { name: "Reason" })).toHaveFocus();
  expect(rpc.submitCompanyAssignmentChange).not.toHaveBeenCalled();
  fireEvent.change(dialog.getByRole("textbox", { name: "Reason" }), {
    target: { value: " revised estimate " },
  });
  fireEvent.click(
    dialog.getByRole("checkbox", { name: "Company assignment price" }),
  );
  fireEvent.change(dialog.getByRole("textbox", { name: "Total price" }), {
    target: { value: "135,50" },
  });
  fireEvent.click(dialog.getByRole("checkbox", { name: "Dates" }));
  fireEvent.click(dialog.getByRole("button", { name: "Add date" }));
  fireEvent.change(dialog.getByLabelText("Date 2 starts"), {
    target: { value: "2030-10-11T09:30" },
  });
  fireEvent.change(dialog.getByLabelText("Date 2 ends"), {
    target: { value: "2030-10-11T11:30" },
  });
  fireEvent.click(submit);
  expect(await dialog.findByRole("alert")).toHaveTextContent(
    "No server confirmation",
  );
  fireEvent.click(submit);
  expect(
    await dialog.findByRole("link", { name: "View request" }),
  ).toHaveAttribute("href", "/changes/server-result");
  const payload = {
    reason: "revised estimate",
    source_version: 7,
    changes: {
      sessions: [
        scheduled,
        {
          starts_at: "2030-10-11T07:30:00.000Z",
          ends_at: "2030-10-11T09:30:00.000Z",
        },
      ],
      gross_amount: 135.5,
      gross_total_amount: 135.5,
      rate_unit: "fixed_total",
    },
  };
  expect(rpc.submitCompanyAssignmentChange).toHaveBeenNthCalledWith(
    1,
    session,
    "claim",
    payload,
    expect.any(String),
  );
  expect(rpc.submitCompanyAssignmentChange.mock.calls[0][3]).toBe(
    rpc.submitCompanyAssignmentChange.mock.calls[1][3],
  );
});

const claimId = "10000000-0000-4000-8000-000000000001";
const jobId = "10000000-0000-4000-8000-000000000002";
const lecturerId = "10000000-0000-4000-8000-000000000003";
const requestId = "10000000-0000-4000-8000-000000000004";
const otherJobId = "10000000-0000-4000-8000-000000000005";
const otherRequestId = "10000000-0000-4000-8000-000000000006";
const jsonCandidate = {
  ...candidate,
  claim_id: claimId,
  current: { ...candidate.current, claim_id: claimId },
};
const exactCandidate = {
  ...jsonCandidate,
  current: {
    ...jsonCandidate.current,
    job_id: jobId,
    course_run_id: null,
    lecturer_id: lecturerId,
  },
};
const historicalRequest = {
  ...change,
  id: requestId,
  claim_id: claimId,
  requester_id: "10000000-0000-4000-8000-000000000007",
  lecturer_id: lecturerId,
  original: exactCandidate.current,
  proposed: { ...exactCandidate.current, location: "Room 2" },
  lecturer_name: null,
  shared_schedule_only: false,
  shared_schedule: null,
  awaiting_coordination: false,
};
const otherRequest = {
  ...historicalRequest,
  id: otherRequestId,
  original: { ...exactCandidate.current, job_id: otherJobId },
};

function queryResponse(data: unknown, error: unknown = null) {
  const request = Object.assign(Promise.resolve({ data, error }), {
    abortSignal: () => request,
  });
  return request;
}

it("keeps the exact proposal available when optional order history needs a retry", async () => {
  rpc.query
    .mockImplementationOnce(() => queryResponse([exactCandidate]))
    .mockImplementationOnce(() => queryResponse(null, { code: "57014" }))
    .mockImplementationOnce(() =>
      queryResponse({ items: [historicalRequest], next_cursor: null }),
    );
  const user = userEvent.setup();
  mount(<CompanyAssignmentChanges jobId={jobId} ownedDispatch />);

  const propose = await screen.findByRole("button", {
    name: "Request an assignment change",
  });
  expect(rpc.query.mock.calls).toEqual([
    ["changeable_assignments_for_link", { p_job_id: jobId, p_claim_id: null }],
  ]);
  const historyHeading = screen.getByText("Change request history");
  await user.click(historyHeading);
  expect(historyHeading).toHaveFocus();

  const error = await screen.findByRole("alert");
  expect(propose).toBeVisible();
  await user.click(within(error).getByRole("button", { name: "Try again" }));
  const submitted = await screen.findByRole("link", { name: /^Submitted/ });
  expect(submitted).toHaveAttribute("href", `/changes/${requestId}`);
  expect(screen.getAllByRole("link", { name: /^Submitted/ })).toHaveLength(1);
  const exactHistory = {
    p_history: null,
    p_job_id: jobId,
    p_company_only: true,
  };
  expect(rpc.query.mock.calls.slice(1)).toEqual([
    ["assignment_change_cases_page", exactHistory],
    ["assignment_change_cases_page", exactHistory],
  ]);
});

it("does not show company actions on an order opened through another role", async () => {
  rpc.query.mockImplementation((name: string, args) =>
    queryResponse(
      name === "assignment_change_cases_page"
        ? {
            items: args?.p_job_id === otherJobId ? [otherRequest] : [],
            next_cursor: null,
          }
        : [],
    ),
  );
  const queryClient = mount(<CompanyAssignmentChanges jobId={jobId} />);
  await waitFor(() => {
    expect(
      queryClient.getQueryState(
        changeCasePageQuery(session.user.id, {
          history: null,
          jobId,
          companyOnly: true,
        }).queryKey,
      )?.status,
    ).toBe("success");
    expect(
      queryClient.getQueryState([
        "changeable-assignments",
        session.user.id,
        "exact",
        jobId,
        null,
      ])?.status,
    ).toBe("success");
  });
  expect(
    screen.queryByRole("heading", { name: "Assignment changes" }),
  ).not.toBeInTheDocument();
  expect(screen.queryByText("Change request history")).not.toBeInTheDocument();
});

const jsonExample = {
  format: "luminovia.assignment.change",
  version: 1,
  claim_id: claimId,
  source_version: 7,
  reason: "Update for the customer's requested dates",
  changes: { scope: "Advanced practical exercises" },
};

it("loads an exact JSON proposal for review before the customer submits it", async () => {
  rpc.submitCompanyAssignmentChange.mockResolvedValue("server-result");
  mount(<CompanyAssignmentChangeLauncher candidates={[jsonCandidate]} />);
  fireEvent.click(
    screen.getByRole("button", { name: "Request an assignment change" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  fireEvent.click(dialog.getByText("Load changes from JSON"));
  const source = dialog.getByRole("textbox", { name: "Change proposal JSON" });
  fireEvent.click(
    dialog.getByRole("button", { name: "Download JSON template" }),
  );
  expect(saveJson).toHaveBeenCalledExactlyOnceWith(
    { ...jsonExample, reason: "", changes: { scope: "Current scope" } },
    "assignment-change-request.json",
  );
  const newSession = {
    starts_at: "2030-10-11T09:30:07.111111+02:00",
    ends_at: "2030-10-11T11:30:00+02:00",
  };
  fireEvent.change(source, {
    target: {
      value: JSON.stringify({
        ...jsonExample,
        changes: {
          ...jsonExample.changes,
          sessions: [newSession, scheduled],
          gross_total_amount: 135.5,
        },
      }),
    },
  });
  fireEvent.click(dialog.getByRole("button", { name: "Load into form" }));
  expect(rpc.submitCompanyAssignmentChange).not.toHaveBeenCalled();
  expect(
    dialog.getByText("The values are ready for review in the form."),
  ).toBeVisible();
  expect(dialog.getByRole("textbox", { name: "Reason" })).toHaveValue(
    jsonExample.reason,
  );
  expect(dialog.getByLabelText("Date 1 starts")).toHaveValue(
    "2030-10-11T09:30",
  );
  expect(dialog.getByRole("textbox", { name: "Total price" })).toHaveValue(
    "135.5",
  );
  expect(dialog.getByRole("checkbox", { name: "Scope of work" })).toBeChecked();
  fireEvent.change(dialog.getByRole("textbox", { name: "Scope of work" }), {
    target: { value: "Reviewed practical exercises" },
  });
  fireEvent.click(dialog.getByRole("button", { name: "Submit request" }));
  await dialog.findByRole("link", { name: "View request" });
  expect(rpc.submitCompanyAssignmentChange).toHaveBeenCalledExactlyOnceWith(
    session,
    claimId,
    {
      reason: jsonExample.reason,
      source_version: 7,
      changes: {
        scope: "Reviewed practical exercises",
        sessions: [scheduled, newSession],
        gross_amount: 135.5,
        gross_total_amount: 135.5,
        rate_unit: "fixed_total",
      },
    },
    expect.any(String),
  );
  expect(rpc.decideCompanyAssignmentChange).not.toHaveBeenCalled();
});

it("loads a file into the JSON editor without changing the proposal", async () => {
  mount(<CompanyAssignmentChangeLauncher candidates={[jsonCandidate]} />);
  fireEvent.click(
    screen.getByRole("button", { name: "Request an assignment change" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  fireEvent.click(dialog.getByText("Load changes from JSON"));
  const body = JSON.stringify(jsonExample);
  const file = new File([body], "proposal.json", { type: "application/json" });
  Object.defineProperty(file, "text", { value: async () => body });
  fireEvent.change(dialog.getByLabelText("Choose JSON file"), {
    target: { files: [file] },
  });
  expect(await dialog.findByDisplayValue(body)).toBeVisible();
  expect(dialog.getByRole("textbox", { name: "Reason" })).toHaveValue("");
  expect(
    dialog.getByRole("checkbox", { name: "Scope of work" }),
  ).not.toBeChecked();
  expect(rpc.submitCompanyAssignmentChange).not.toHaveBeenCalled();
});

it("leaves form values intact when JSON is stale, targets another order or includes unavailable fields", () => {
  mount(
    <CompanyAssignmentChangeLauncher
      candidates={[
        {
          ...jsonCandidate,
          schedule_editable: false,
          customer_price: null,
        },
      ]}
    />,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Request an assignment change" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  fireEvent.click(dialog.getByText("Load changes from JSON"));
  const reason = dialog.getByRole("textbox", { name: "Reason" });
  fireEvent.change(reason, { target: { value: "Keep the ongoing draft" } });
  const source = dialog.getByRole("textbox", { name: "Change proposal JSON" });
  const load = dialog.getByRole("button", { name: "Load into form" });

  for (const [invalid, error] of [
    [
      { ...jsonExample, source_version: 6 },
      "The assignment has changed since this JSON version",
    ],
    [
      { ...jsonExample, claim_id: "10000000-0000-4000-8000-000000000002" },
      "The JSON belongs to a different assignment",
    ],
    [
      { ...jsonExample, changes: { sessions: [scheduled] } },
      "At least one field cannot be proposed",
    ],
    [
      { ...jsonExample, changes: { gross_total_amount: 10 } },
      "At least one field cannot be proposed",
    ],
    [
      { ...jsonExample, changes: { lecturer_id: claimId } },
      "The JSON is invalid",
    ],
  ] as const) {
    fireEvent.change(source, { target: { value: JSON.stringify(invalid) } });
    fireEvent.click(load);
    expect(dialog.getByRole("alert")).toHaveTextContent(error);
    expect(reason).toHaveValue("Keep the ongoing draft");
    expect(
      dialog.getByRole("checkbox", { name: "Scope of work" }),
    ).not.toBeChecked();
  }
  expect(rpc.submitCompanyAssignmentChange).not.toHaveBeenCalled();
});

it("applies the exact reviewed version through one management decision", async () => {
  rpc.decideCompanyAssignmentChange.mockResolvedValue("request");
  mount(<CompanyAssignmentChangeReview change={change} />);
  const approve = screen.getByRole("button", { name: "Approve and apply" });
  const reject = screen.getByRole("button", { name: "Reject request" });
  expect(approve).toBeDisabled();
  expect(reject).toBeDisabled();
  fireEvent.click(
    screen.getByRole("checkbox", { name: "I reviewed the proposed change." }),
  );
  fireEvent.click(approve);
  expect(await screen.findByText("The decision was saved.")).toBeVisible();
  expect(rpc.decideCompanyAssignmentChange).toHaveBeenCalledWith(
    session,
    "request",
    "approve",
    3,
    "",
    expect.any(String),
  );
  expect(rpc.decideCompanyAssignmentChange).toHaveBeenCalledOnce();
});

it("offers rejection with a reason when management lacks approval rights", async () => {
  rpc.decideCompanyAssignmentChange.mockResolvedValue("request");
  mount(
    <CompanyAssignmentChangeReview
      change={{ ...change, can_approve: false }}
    />,
  );
  expect(
    screen.queryByRole("button", { name: "Approve and apply" }),
  ).toBeNull();
  const reject = screen.getByRole("button", { name: "Reject request" });
  expect(reject).toBeDisabled();
  fireEvent.change(
    screen.getByRole("textbox", { name: "Reason for the decision" }),
    { target: { value: " no rooms available " } },
  );
  fireEvent.click(reject);
  await screen.findByText("The decision was saved.");
  expect(rpc.decideCompanyAssignmentChange).toHaveBeenCalledWith(
    session,
    "request",
    "reject",
    3,
    "no rooms available",
    expect.any(String),
  );
});
