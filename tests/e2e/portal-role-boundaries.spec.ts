import { expect, test } from "@playwright/test";
import { randomUUID } from "node:crypto";
import { actor, api, checked, login } from "./helpers/accounts-support";

const actors = [
  { name: "admin", primary: "admin" },
  { name: "management", primary: "management" },
  { name: "company", primary: "client", landing: "/" },
  { name: "participant", primary: "participant", landing: "/learning" },
  { name: "guest", primary: "guest", landing: "/profile" },
  { name: "lecturer", primary: "lecturer", teaches: true },
  { name: "senior lecturer", primary: "senior_lecturer", teaches: true },
  {
    name: "management, company, lecturer and participant",
    primary: "management",
    additional: ["client", "lecturer", "participant"],
    teaches: true,
  },
] as const;

const claimTerms = /^(Konditionen akzeptieren|Accept the terms)$/i;
const claimAssignment = /^(Auftrag übernehmen|Claim now)$/i;
const submitInvoice = /^(Rechnung einreichen|Submit invoice)$/i;

test.skip(
  process.env.PORTAL_TEST_MODE !== "1",
  "Role fixtures require the isolated portal test project.",
);

for (const role of actors) {
  test(`${role.name} sees only the assigned workflow controls`, async ({
    page,
    isMobile,
  }) => {
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const job = randomUUID();
    const organisation = randomUUID();
    const title = `Fictional teaching offer ${job.slice(0, 8)}`;
    const displayName =
      "additional" in role
        ? "Fictional Academic Programme Management and Customer Collaboration Coordinator for Continuous Professional Development"
        : `Fictional ${role.name}`;
    const profile = await actor(displayName, role.primary);
    const teaching = "teaches" in role;
    const canClaim = teaching || role.primary === "admin";
    const company = role.primary === "client" || "additional" in role;
    const language = isMobile ? "de" : "en";

    try {
      if ("additional" in role) {
        await checked(
          service.from("user_roles").insert(
            role.additional.map((additional) => ({
              user_id: profile.id,
              role: additional,
            })),
          ),
        );
      }
      if (company) {
        await checked(
          service.from("organisations").insert({
            id: organisation,
            name: `Fictional company ${organisation.slice(0, 8)}`,
          }),
        );
        await checked(
          service.from("client_organisation_memberships").insert({
            user_id: profile.id,
            organisation_id: organisation,
          }),
        );
      }
      await checked(
        service
          .from("profiles")
          .update({ locale: language })
          .eq("id", profile.id),
      );
      await checked(
        service.from("jobs").insert({
          id: job,
          title,
          customer_name: "Fictional company",
          delivery_type: "online",
          status: "published",
          amount: 200,
          total_amount: 200,
          currency: "EUR",
          rate_unit: "fixed_total",
          terms: "Fictional terms",
          requires_contract: false,
        }),
      );
      await checked(
        service.from("job_sessions").insert({
          job_id: job,
          starts_at: "2051-06-03T08:00:00Z",
          ends_at: "2051-06-03T10:00:00Z",
        }),
      );

      const destination =
        "landing" in role ? new RegExp(`${role.landing}$`) : /\/$/;
      const restricted =
        role.primary === "participant" || role.primary === "guest";
      await login(page, profile.email, restricted ? destination : /\/$/);
      await expect(page.locator("html")).toHaveAttribute("lang", language);
      if (teaching || company || role.primary === "participant") {
        await test.step("Apply audience rules to direct course URLs", async () => {
          const notFound = page.getByRole("heading", {
            name: /Diese Seite wurde nicht gefunden|This page could not be found/,
          });
          if (teaching && !("additional" in role)) {
            await page.goto("/my-reviews");
            await expect(notFound).toBeVisible();
            await expect(page).toHaveURL(/\/my-reviews$/);
          }
          if (role.primary === "client") {
            await page.goto(`/readiness/${randomUUID()}`);
            await expect(notFound).toBeVisible();
          }
          if (role.primary === "participant" || company) {
            await page.goto("/my-reviews");
            await expect(
              page.getByRole("heading", {
                name: /Dozent:innen bewerten|Review lecturers/,
              }),
            ).toBeVisible();
          }
          if (role.primary === "participant") {
            const courses = page.getByRole("navigation", {
              name: /LMS-Bereiche|LMS sections/,
            });
            await expect(courses).toBeVisible();
            const picker = courses.getByRole("combobox", { name: /^(LMS-Bereich|LMS section)$/ });
            const compact = await picker.isVisible();
            const openPickerSection = courses.getByRole("button", {
              name: /^(LMS-Bereich öffnen|Open LMS section)$/,
            });
            async function openSection(section: "courses" | "reviews") {
              const isCatalogue = section === "courses";
              const path = isCatalogue ? "/lms" : "/lms?view=reviews";
              if (compact) {
                const current = new URL(page.url());
                if (current.pathname + current.search !== path) {
                  await picker.selectOption(section);
                  await expect(openPickerSection).toBeEnabled();
                  await openPickerSection.click();
                }
              } else {
                const link = courses.getByRole("link", {
                  name: isCatalogue ? /^(Kurse|Courses)$/ : /Dozent:innen bewerten|Review lecturers/,
                });
                await expect(link).toHaveAttribute("href", path);
                await link.click();
              }
              await expect(page).toHaveURL((url) => url.pathname + url.search === path);
              if (compact) {
                // React can render the previous active section after the URL changes.
                // The next selection must start from the newly committed section.
                await expect(picker).toHaveValue(section);
                await expect(openPickerSection).toBeDisabled();
              }
            }
            // The compact picker starts on the already selected legacy reviews section.
            if (compact) await openSection("courses");
            await openSection("reviews");
            await openSection("courses");
          }
          await page.goto("/");
          await expect(page).toHaveURL(restricted ? destination : /\/$/);
        });
      }
      const viewport = page.viewportSize()!;
      for (const width of [320, 390, 768, 1024, 1440, 1920]) {
        await page.setViewportSize({ width, height: viewport.height });
        await expect
          .poll(
            () => page.evaluate(() => document.documentElement.scrollWidth),
            { message: `${role.name} dashboard at ${width}px` },
          )
          .toBeLessThanOrEqual(width);
        if (width === 390 && role.primary === "participant") {
          const menu = page.locator(".topbar .account-menu");
          const trigger = menu.locator(":scope > summary");
          await trigger.click();
          const theme = menu.getByRole("combobox", {name: /^(Farbschema|Theme)$/});
          await expect(theme).toBeVisible();
          const fitsTheme = await theme
            .evaluate((control) => {
              if (!(control instanceof HTMLSelectElement)) {
                throw new TypeError("The theme preference must be a select");
              }
              // Measure an unconstrained clone while attached, then always
              // remove it so a failed layout read cannot alter the page.
              const natural = control.cloneNode(true) as HTMLSelectElement;
              natural.style.position = "absolute";
              natural.style.maxWidth = "none";
              natural.style.width = "max-content";
              control.after(natural);
              try {
                return control.offsetWidth >= natural.offsetWidth;
              } finally {
                natural.remove();
              }
            });
          expect(fitsTheme).toBe(true);
          await trigger.press("Escape");
          await expect(menu).toHaveJSProperty("open", false);
          const avatar = await page
            .locator(".account-menu .profile-avatar")
            .boundingBox();
          expect(avatar?.width).toBeGreaterThanOrEqual(32);
          expect(avatar?.width).toBe(avatar?.height);
        }
        if (width === 390 && "additional" in role) {
          const metrics = page.locator(".dashboard-metric");
          await expect(metrics.first()).toBeVisible();
          for (const metric of await metrics.all()) {
            // Measure both elements in the same layout after resizing.
            await expect
              .poll(() =>
                metric.evaluate((link) => {
                  const label = link.querySelector(":scope > span");
                  if (!label) return false;
                  // The forecast label reserves arrow space as padding. Check text ink, not the span box.
                  const labelText = document.createRange();
                  labelText.selectNodeContents(label);
                  const lines = [...labelText.getClientRects()].filter((line) => line.width > 0);
                  const arrow = link
                    .querySelector(".dashboard-metric-arrow")
                    ?.getBoundingClientRect();
                  const card = link.getBoundingClientRect();
                  return lines.length > 0 && lines.every((line) =>
                    line.left >= card.left && line.right <= card.right &&
                    (!arrow?.width || line.right <= arrow.left || line.bottom <= arrow.top || line.top >= arrow.bottom),
                  );
                }),
              )
              .toBe(true);
          }
        }
        if ("additional" in role && width === 1440) {
          const search = page.getByRole("searchbox", {
            name: /^(Search the portal|Im Portal suchen)$/,
          });
          await expect
            .poll(async () => (await search.boundingBox())?.width ?? 0)
            .toBeGreaterThanOrEqual(120);
          await expect(page.locator(".account-menu > summary")).toContainText(
            displayName,
          );
        }
      }
      await page.setViewportSize(viewport);
      const sidebarLink = (href: string) =>
        page.locator(`.sidebar a[href="${href}"]`);
      if (role.primary === "lecturer" || role.primary === "senior_lecturer") {
        await test.step("Open the visible teaching navigation on desktop and mobile", async () => {
          const nav = isMobile
            ? page.locator("#mobile-shell-navigation")
            : page.locator(".sidebar nav");
          const main = page.getByRole("main");
          for (const destination of [
            "/calendar", "/courses", "/chats", "/finance",
            "/people", "/assistance",
          ]) {
            if (isMobile) await page.locator(".mobile-more > summary").click();
            const link = nav.locator(`a[href="${destination}"]`);
            await expect(link).toBeVisible();
            await link.click();
            await expect(page).toHaveURL((url) => url.pathname === destination);
            await expect(main.getByRole("heading", { level: 1 }).first()).toBeVisible();
            await expect(
              main.getByRole("heading", {
                name: /Diese Seite wurde nicht gefunden|This page could not be found/,
              }),
            ).toHaveCount(0);
          }
          const accountMenu = page.locator(".topbar .account-menu");
          await accountMenu.locator(":scope > summary").click();
          await accountMenu.getByRole("link", { name: /^(Meine Dateien|My files)$/ }).click();
          await expect(page).toHaveURL((url) => url.pathname === "/files");
          await expect(main.getByRole("heading", { name: /^(Dateizentrale|File centre)$/ })).toBeVisible();
          if (isMobile) {
            await page.locator(".mobile-dashboard-link").click();
            await expect(page).toHaveURL((url) => url.pathname === "/");
            await expect(main.getByRole("heading", { level: 1 }).first()).toBeVisible();
          }
        });
      }
      const consent = page.getByRole("checkbox", { name: claimTerms });
      const claim = page.getByRole("button", { name: claimAssignment });

      await page.goto(`/jobs/${job}`);
      if (role.primary === "client") {
        await expect(
          page.getByText(
            /^(Dieser Auftrag ist derzeit nicht verfügbar\.|This job is currently unavailable\.)$/,
          ),
        ).toBeVisible();
        await expect(page.getByRole("heading", { name: title })).toHaveCount(0);
        await expect(sidebarLink("/jobs")).toHaveCount(0);
      } else if ("landing" in role) {
        await expect(page).toHaveURL(destination);
        await expect(sidebarLink("/jobs")).toHaveCount(0);
      } else {
        await expect(page.getByRole("heading", { name: title })).toBeVisible();
        await expect(consent).toHaveCount(canClaim ? 1 : 0);
      }
      await expect(claim).toHaveCount(canClaim ? 1 : 0);
      if (canClaim) {
        await expect(claim).toBeDisabled();
        await consent.check();
        await expect(claim).toBeEnabled();
      }

      await page.goto(`/finance?claim=${randomUUID()}`);
      if ("landing" in role) {
        await expect(page).toHaveURL(destination);
        if (role.primary === "client") {
          // The URL can update before the redirected workspace has rendered.
          await expect(
            page.locator(".dashboard-page h1"),
          ).toBeVisible();
          if (isMobile) {
            const menu = page.locator("details.mobile-more");
            await menu.getByLabel("Mehr", { exact: true }).tap();
            await expect(menu).toHaveJSProperty("open", true);
            await menu
              .getByRole("link", { name: "Unternehmensfinanzen", exact: true })
              .tap();
          } else {
            await sidebarLink("/client/finance").click();
          }
          await expect(page).toHaveURL(/\/client\/finance\/accounting$/);
          await expect(
            page.getByRole("heading", {
              level: 1,
              name: /^(Buchhaltung|Accounting)$/i,
            }),
          ).toBeVisible();
          await expect(
            page.getByRole("button", { name: submitInvoice }),
          ).toHaveCount(0);
          const companyFinance = page.getByRole("main").getByRole("navigation", {
            name: /^(Unternehmensfinanzen|Company finances)$/i,
          });
          await companyFinance
            .getByRole("link", { name: /^(Exporte|Exports)$/i })
            .click();
          await expect(page).toHaveURL(/\/client\/finance\/exports$/);
          await expect(
            page.getByRole("heading", {
              level: 1,
              name: /^(Exporte|Exports)$/i,
            }),
          ).toBeVisible();
          const source = page.getByLabel(/^(Rechnungsquelle|Invoice source)$/i);
          await expect(source).toHaveValue("customer");
          await expect(source.locator("option")).toHaveCount(1);
          await expect(
            page.getByRole("button", { name: submitInvoice }),
          ).toHaveCount(0);
        } else {
          await expect(sidebarLink("/finance")).toHaveCount(0);
        }
      } else {
        const dialog = page.getByRole("dialog", { name: submitInvoice });
        if (teaching) {
          await expect(dialog).toBeVisible();
          await dialog
            .getByRole("button", { name: /^(Schließen|Close)$/i })
            .click();
        }
        await expect(page).toHaveURL(
          teaching ? /\/finance$/ : /\/admin\/finance\?claim=/,
        );
        await expect(
          page.getByRole("heading", {
            level: 1,
            name: teaching
              ? /^(Meine Finanzen|My finances)$/i
              : /^(Plattformfinanzen|Platform finances)$/i,
          }),
        ).toBeVisible();
        await expect(
          page.getByRole("button", { name: submitInvoice }),
        ).toHaveCount(teaching ? 1 : 0);
        await expect(dialog).toHaveCount(0);
      }

      await page.goto("/files");
      if (restricted) {
        await expect(page).toHaveURL(destination);
        await expect(sidebarLink("/files")).toHaveCount(0);
      } else {
        await page
          .getByRole("button", { name: /^(Datei hochladen|Upload file)$/i })
          .click();
        await expect(
          page.getByRole("combobox", { name: /^(Kategorie|Category)$/i }),
        ).toBeVisible();
        await expect(
          page.getByRole("option", { name: /^(Rechnung|Invoice)$/i }),
        ).toHaveCount(teaching ? 1 : 0);
      }

      if (role.primary === "guest") {
        await page.goto("/notifications");
        await expect(page).toHaveURL(destination);
        await expect(sidebarLink("/notifications")).toHaveCount(0);
      }

      if ("additional" in role) {
        await checked(
          service
            .from("user_roles")
            .delete()
            .eq("user_id", profile.id)
            .eq("role", "lecturer"),
        );
        await page.goto(`/jobs/${job}`);
        await expect(page.getByRole("heading", { name: title })).toBeVisible();
        await expect(consent).toHaveCount(0);
        await expect(claim).toHaveCount(0);
        for (const href of ["/jobs", "/client/finance", "/lms"]) {
          await expect(sidebarLink(href)).toHaveCount(1);
        }
      }
    } finally {
      await checked(service.from("jobs").delete().eq("id", job));
      if (company) {
        await checked(
          service
            .from("client_organisation_memberships")
            .delete()
            .eq("user_id", profile.id)
            .eq("organisation_id", organisation),
        );
        await checked(
          service.from("organisations").delete().eq("id", organisation),
        );
      }
      await checked(service.auth.admin.deleteUser(profile.id));
    }
  });
}
