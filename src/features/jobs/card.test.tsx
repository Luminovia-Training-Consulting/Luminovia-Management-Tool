/** A prospective role quote is displayed only when the server actually supplied it. */
import { afterEach, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { JobCard } from "./card";
import type { Job } from "../../lib/types";
import i18n from "../../lib/i18n";

afterEach(cleanup);
const job: Job = {
  id: "fictional-job",
  title: "Fictional restricted offer",
  description: "",
  customer_name: "Fictional academy",
  delivery_type: "online",
  location: "",
  time_zone: "Europe/Berlin",
  status: "published",
  amount: null,
  total_amount: null,
  currency: "EUR",
  rate_unit: "fixed_total",
  terms: "Fictional",
  terms_version: 3,
  requires_contract: false,
  claim_deadline: null,
  job_sessions: [],
  job_requirements: [],
};
it("renders restricted text in DE/EN without inventing a numeric compensation", async () => {
  await i18n.changeLanguage("de");
  const view = render(
    <MemoryRouter>
      <JobCard job={job} />
    </MemoryRouter>,
  );
  expect(screen.getByText("Honorar geschützt")).toBeVisible();
  expect(screen.queryByText(/0,00/)).not.toBeInTheDocument();
  await i18n.changeLanguage("en");
  view.rerender(
    <MemoryRouter>
      <JobCard job={job} />
    </MemoryRouter>,
  );
  expect(screen.getByText("Compensation restricted")).toBeVisible();
});
it("retains an explicitly supplied real zero quote and the current tier's positive quote", async () => {
  await i18n.changeLanguage("de");
  const view = render(
    <MemoryRouter>
      <JobCard job={{ ...job, amount: 0, total_amount: 0 }} />
    </MemoryRouter>,
  );
  expect(screen.getByText(/0,00/)).toBeVisible();
  view.rerender(
    <MemoryRouter>
      <JobCard
        job={{ ...job, amount: 500, total_amount: 500, terms_version: 32 }}
      />
    </MemoryRouter>,
  );
  expect(screen.getByText(/500,00/)).toBeVisible();
  expect(screen.queryByText("Honorar geschützt")).not.toBeInTheDocument();
});

it("provides one native focusable link for the full card without duplicate arrow controls", async () => {
  await i18n.changeLanguage("de");
  render(
    <MemoryRouter>
      <JobCard job={job} />
    </MemoryRouter>,
  );
  const links = screen.getAllByRole("link");
  expect(links).toHaveLength(1);
  expect(links[0]).toHaveAccessibleName(job.title);
  expect(links[0]).toHaveAttribute("href", `/jobs/${job.id}`);
  expect(screen.queryByRole("button")).not.toBeInTheDocument();
});

it("describes the redacted customer while leaving the offer available", async () => {
  await i18n.changeLanguage("en");
  render(
    <MemoryRouter>
      <JobCard job={{ ...job, customer_name: "", customer_hidden: true }} />
    </MemoryRouter>,
  );
  expect(
    screen.getByText("Company details are currently hidden"),
  ).toBeVisible();
  expect(screen.getByRole("link", { name: job.title })).toBeVisible();
});

it("shows the reviewed teaching dates and actual day count across Berlin's time change", async () => {
  await i18n.changeLanguage("de");
  render(
    <MemoryRouter>
      <JobCard
        job={job}
        trainingBlock={{
          job_id: job.id,
          code: "EX1",
          department: "Beispielfach",
          session_count: 7,
          scheduled_minutes: 1995,
          starts_at: "2027-03-26T08:00:00+01:00",
          ends_at: "2027-04-02T11:15:00+02:00",
        }}
      />
    </MemoryRouter>,
  );
  expect(
    screen.getByRole("link", { name: `EX1 · ${job.title}` }),
  ).toBeVisible();
  expect(screen.getByText("Beispielfach")).toBeVisible();
  expect(screen.getByText(/08:00.*11:15/)).toBeVisible();
  expect(screen.getByText(/7 Unterrichtstage/)).toBeVisible();
});
