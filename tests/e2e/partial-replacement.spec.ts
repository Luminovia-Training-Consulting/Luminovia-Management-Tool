import { expect, test } from "@playwright/test";
import { randomUUID } from "node:crypto";
import {
  actor,
  adminLogin,
  api,
  bookableLecturer,
  checked,
} from "./helpers/accounts-support";

const day = 86400000;

test.skip(
  process.env.PORTAL_TEST_MODE !== "1",
  "Requires a disposable runtime.",
);

test("staff sees the assigned lecturer without individual coverage, fees or repeated dates", async ({
  page,
}) => {
  test.setTimeout(90000);
  const tag = randomUUID().slice(0, 8);
  const manager = await actor(`Fictional manager ${tag}`, "admin");
  const source = await bookableLecturer(`Fictional source ${tag}`);
  const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
  const job = randomUUID();
  const claim = randomUUID();
  const time = Date.now();
  const slots = [-3, 10, 12].map((date) => ({
    id: randomUUID(),
    starts_at: new Date(time + date * day).toISOString(),
    ends_at: new Date(time + date * day + 3600000).toISOString(),
  }));
  await checked(
    service.from("jobs").insert({
      id: job,
      title: `Fictional course ${tag}`,
      customer_name: "Fictional customer",
      status: "filled",
      delivery_type: "online",
      amount: 650,
      total_amount: 650,
      currency: "EUR",
      rate_unit: "fixed_total",
      terms: "Fictional original terms",
    }),
  );
  await checked(
    service.from("job_sessions").insert(
      slots.map(({ starts_at, ends_at }) => ({
        job_id: job,
        starts_at,
        ends_at,
      })),
    ),
  );
  await checked(
    service.from("job_claims").insert({
      id: claim,
      job_id: job,
      lecturer_id: source.id,
      idempotency_key: randomUUID(),
      status: "confirmed",
      amount: 650,
      total_amount: 650,
      currency: "EUR",
      rate_unit: "fixed_total",
      terms: "Fictional original terms",
      terms_version: 1,
    }),
  );
  await checked(
    service.from("assignment_sessions").insert(
      slots.map((slot) => ({
        ...slot,
        claim_id: claim,
        lecturer_id: source.id,
      })),
    ),
  );
  await adminLogin(page, manager);
  await page.goto(`/jobs/${job}`);
  const history = page.getByRole("region", {
    name: "Zuweisung und Auftragsverlauf",
  });
  await expect(
    history.getByText(`Fictional source ${tag}`, { exact: true }),
  ).toBeVisible();
  await expect(
    history.getByRole("button", { name: "Einzelne Termine vertreten" }),
  ).toHaveCount(0);
  await expect(
    history.getByRole("link", { name: /Termine oder Honorar/ }),
  ).toHaveCount(0);
  await expect(
    history.getByText(/Termine anzeigen|Maximale Dozierendenvergütung/),
  ).toHaveCount(0);
});
