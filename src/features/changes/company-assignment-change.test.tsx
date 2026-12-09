/** The company requests specific changes, and management decides the reviewed version. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import {
  CompanyAssignmentChangeLauncher,
  CompanyAssignmentChangeReview,
} from "./company-assignment-change";
import type { AssignmentChange, ChangeCandidate } from "./schema";

const rpc = vi.hoisted(() => ({
  submitCompanyAssignmentChange: vi.fn(),
  decideCompanyAssignmentChange: vi.fn(),
}));
vi.mock("./company-assignment-change-api", () => rpc);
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
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter>{children}</MemoryRouter>
    </QueryClientProvider>,
  );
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
