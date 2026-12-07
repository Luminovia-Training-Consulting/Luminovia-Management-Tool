/** A filled offer exposes neither waitlist controls nor a second allocation path. */
import { expect, test } from "@playwright/test";
import { randomUUID } from "node:crypto";
import {
  api,
  bookableLecturer,
  checked,
  login,
} from "./helpers/accounts-support";

test("a filled offer and the marketplace do not expose job waitlists", async ({
  page,
}) => {
  const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
  const assigned = await bookableLecturer("Fictional assigned lecturer");
  const visitor = await bookableLecturer("Fictional visiting lecturer");
  const assignedApi = api(process.env.SUPABASE_ANON_KEY!);
  await checked(
    assignedApi.auth.signInWithPassword({
      email: assigned.email,
      password: process.env.E2E_PASSWORD!,
    }),
  );
  const job = randomUUID();
  try {
    await checked(
      service.from("jobs").insert({
        id: job,
        title: "Fictional single-assignment offer",
        customer_name: "Fictional course company",
        delivery_type: "online",
        status: "published",
        amount: 123,
        total_amount: 123,
        currency: "EUR",
        rate_unit: "fixed_total",
        terms: "Fictional assignment terms",
        requires_contract: false,
      }),
    );
    await checked(
      service.from("job_sessions").insert({
        job_id: job,
        starts_at: "2047-06-01T08:00:00Z",
        ends_at: "2047-06-01T14:00:00Z",
      }),
    );
    const claim = await checked(
      assignedApi.rpc("claim_job", {
        p_job_id: job,
        p_idempotency_key: randomUUID(),
        p_terms_version: 1,
      }),
    );
    expect(claim.status).toBe("confirmed");

    await login(page, visitor.email);
    const waitlistRequests: string[] = [];
    page.on("request", (request) => {
      const path = new URL(request.url()).pathname;
      if (
        ["job_waitlist", "my_job_waitlist", "set_job_waitlist"].some(
          (endpoint) => path.endsWith(`/rpc/${endpoint}`),
        )
      )
        waitlistRequests.push(path);
    });
    await page.goto(`/jobs/${job}`);
    await expect(
      page
        .getByText("Dieser Auftrag ist derzeit nicht verfügbar.", {
          exact: true,
        })
        .or(
          page.getByRole("heading", {
            name: "Fictional single-assignment offer",
          }),
        ),
    ).toBeVisible();
    await expect(page.getByText(/Warteliste/)).toHaveCount(0);
    await expect(
      page.getByRole("button", { name: "Auftrag übernehmen" }),
    ).toHaveCount(0);

    await page.getByRole("link", { name: "Zurück", exact: true }).click();
    await expect(page).toHaveURL(/\/jobs$/);
    await expect(page.getByText(/Warteliste/)).toHaveCount(0);
    expect(waitlistRequests).toEqual([]);

    expect(
      await checked(
        service
          .from("assignment_sessions")
          .select("id")
          .eq("lecturer_id", visitor.id),
      ),
    ).toEqual([]);
  } finally {
    await assignedApi.auth.signOut();
  }
});
