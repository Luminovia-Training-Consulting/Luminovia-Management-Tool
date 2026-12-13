// @vitest-environment node
/** A view export keeps current role redactions and the actor's agreed schedule and terms. */
import { expect, it } from "vitest";
import { jobSchema } from "./discovery-schema";
import { assignmentView } from "./assignment-view";

const id = "32561f3d-af00-4779-bbef-ba75504d263a";
const session = {
  id,
  job_id: id,
  starts_at: "2030-10-10T09:00:00Z",
  ends_at: "2030-10-10T12:00:00Z",
};
const job = jobSchema.parse({
  id,
  title: "Fictional order",
  description: "Teaching",
  customer_name: "Hidden customer",
  customer_hidden: true,
  delivery_type: "online",
  location: "",
  time_zone: "Europe/Berlin",
  status: "filled",
  amount: 150,
  total_amount: 150,
  currency: "EUR",
  rate_unit: "fixed_total",
  terms: "Current terms",
  terms_version: 2,
  requires_contract: false,
  claim_deadline: null,
  created_at: session.starts_at,
  capacity: 1,
  capacity_basis: "single_position",
  job_sessions: [session],
  job_requirements: [],
  confirmed_count: 1,
  open_positions: 0,
});
const claim = {
  terms: "Agreed terms",
  amount: 120,
  total_amount: 120,
  rate_unit: "fixed_total" as const,
  currency: "EUR" as const,
  assignment_sessions: [
    {
      ...session,
      claim_id: id,
      starts_at: "2030-10-10T10:00:00Z",
      released_at: null,
    },
  ],
};

it("uses the visible accepted terms and never writes undisclosed company or session identifiers", () => {
  const view = assignmentView(job, claim).assignment;
  expect(view).toMatchObject({
    scope: "assigned",
    terms: "Agreed terms",
    compensation: { total_amount: 120 },
    sessions: [{ starts_at: "2030-10-10T10:00:00Z", ends_at: session.ends_at }],
  });
  expect(view).not.toHaveProperty("organisation_name");
  expect(view.sessions[0]).not.toHaveProperty("id");
});

it("keeps a company dispatch projection separate from private lecturer terms and money", () => {
  const view = assignmentView(
    { ...job, dispatch_only: true, customer_hidden: false },
    claim,
  ).assignment;
  expect(view).toMatchObject({
    scope: "company",
    organisation_name: "Hidden customer",
  });
  expect(view).not.toHaveProperty("compensation");
  expect(view).not.toHaveProperty("terms");
  expect(view.sessions).toEqual([
    { starts_at: session.starts_at, ends_at: session.ends_at },
  ]);
});
