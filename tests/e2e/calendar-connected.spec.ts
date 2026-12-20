import {expect, test} from "@playwright/test";
import {randomUUID} from "node:crypto";
import {actor, api, checked, login, signOut} from "./helpers/accounts-support";
import { selectPortalPreference } from "./helpers/preferences";

/** Exercise responsive calendar tools and real subscription/offline actions with disposable fictional records. */
test("calendar secret links and explicit minimal offline schedule survive reload and clear on logout", async ({
                                                                                                                  page,
                                                                                                              }) => {
    test.setTimeout(120000);
    const owner = await actor(
            "Fictional connected calendar lecturer",
            "lecturer",
        ),
        service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const job = randomUUID(),
        organisation = randomUUID(),
        template = randomUUID(),
        run = randomUUID(),
        claim = randomUUID(),
        assignment = randomUUID(),
        privateEvent = randomUUID();
    const day = new Date(Date.now() + 2 * 86400000);
    day.setUTCHours(9, 0, 0, 0);
    const starts = day.toISOString(),
        ends = new Date(day.getTime() + 3600000).toISOString(),
        privateStarts = new Date(day.getTime() + 3 * 3600000).toISOString(),
        privateEnds = new Date(day.getTime() + 4 * 3600000).toISOString();
    try {
        await checked(
            service.from("organisations").insert({
                id: organisation,
                name: "Fictional calendar customer",
            }),
        );
        // Customer provenance is attached to the actual course run.
        await checked(service.from("course_templates").insert({
            id: template, title: "Fictional calendar curriculum",
        }));
        await checked(service.from("course_runs").insert({
            id: run, template_id: template, organisation_id: organisation,
        }));
        await checked(
            service.from("jobs").insert({
                id: job,
                course_run_id: run,
                title: "Fictional offline teaching",
                customer_name: "PRIVATE CUSTOMER",
                delivery_type: "online",
                status: "filled",
                location: "https://private.invalid/class",
                amount: 321,
                currency: "EUR",
                rate_unit: "fixed_total",
                total_amount: 321,
                terms: "PRIVATE COMMERCIAL TERMS",
            }),
        );
        await checked(
            service.from("job_claims").insert({
                id: claim,
                job_id: job,
                lecturer_id: owner.id,
                idempotency_key: randomUUID(),
                amount: 321,
                currency: "EUR",
                rate_unit: "fixed_total",
                total_amount: 321,
                terms: "PRIVATE COMMERCIAL TERMS",
                terms_version: 1,
            }),
        );
        await checked(
            service.from("assignment_sessions").insert({
                id: assignment,
                claim_id: claim,
                lecturer_id: owner.id,
                starts_at: starts,
                ends_at: ends,
            }),
        );
        await checked(
            service.from("personal_events").insert({
                id: privateEvent,
                user_id: owner.id,
                title: "PRIVATE APPOINTMENT",
                starts_at: privateStarts,
                ends_at: privateEnds,
                time_zone: "Europe/Berlin",
            }),
        );
        await login(page, owner.email);
        await page.goto(`/calendar?assignment=${randomUUID()}#calendar-check`);
        const unavailable = page.getByText(
            "Für den verlinkten Auftrag ist kein bestätigter Termin verfügbar.",
            {exact: true},
        );
        await expect(unavailable).toBeVisible();
        await page.getByRole("button", {name: "Hinweis schließen", exact: true}).click();
        await expect(unavailable).toHaveCount(0);
        await expect(page).toHaveURL(/\/calendar#calendar-check$/);
        await page.goto(`/calendar?assignment=${job}`);
        const views = page.getByRole("group", {
            name: "Kalenderansicht",
            exact: true,
        });
        await views.getByRole("button", {name: "Monat", exact: true}).click();
        const tools = page.locator(".calendar-tools"),
            toolSummary = tools.locator(":scope > summary");
        await toolSummary.click();
        await page
            .getByLabel("Eigene private Termine", {exact: true})
            .selectOption("#E6E0F0");
        await page
            .getByLabel("Von Unternehmen erstellte Kurse und Aufträge", {exact: true})
            .selectOption("#F5DDE7");
        await page
            .getByRole("button", {name: "Kalenderfarben speichern", exact: true})
            .click();
        await expect(
            page.getByText("Deine Kalenderfarben wurden gespeichert.", {
                exact: true,
            }),
        ).toBeVisible();
        await expect(
            page
                .locator(".fc-event")
                .filter({hasText: "PRIVATE APPOINTMENT"})
                .first(),
        ).toHaveCSS("background-color", "rgb(230, 224, 240)");
        await expect(
            page
                .locator(".fc-event")
                .filter({hasText: "Fictional offline teaching"})
                .first(),
        ).toHaveCSS("background-color", "rgb(245, 221, 231)");
        await views.getByRole("button", {name: "Termine", exact: true}).click();
        for (const [title, colour] of [
            ["PRIVATE APPOINTMENT", "rgb(230, 224, 240)"],
            ["Fictional offline teaching", "rgb(245, 221, 231)"],
        ]) {
            await expect(
                page.locator(".fc-list-event")
                    .filter({hasText: title})
                    .locator(".fc-list-event-dot")
                    .first(),
            ).toHaveCSS("border-top-color", colour);
        }
        await page.reload();
        await toolSummary.click();
        await expect(
            page.getByLabel("Eigene private Termine", {exact: true}),
        ).toHaveValue("#E6E0F0");
        await expect(
            page.getByLabel("Von Unternehmen erstellte Kurse und Aufträge", {exact: true}),
        ).toHaveValue("#F5DDE7");
        await toolSummary.click();
        await expect(tools).not.toHaveAttribute("open");
        // The next tab stop after the tools can be replaced while FullCalendar
        // mounts after reload. Check both directions against the stable filter.
        await expect(
            page.locator(".fc-event").filter({hasText: "Fictional offline teaching"}).first(),
        ).toBeVisible();
        const filterSummary = page.locator(".calendar-filter-menu > summary");
        await toolSummary.focus();
        await expect(toolSummary).toBeFocused();
        await page.keyboard.press("Shift+Tab");
        await expect(filterSummary).toBeFocused();
        await page.keyboard.press("Tab");
        await expect(toolSummary).toBeFocused();
        await page.keyboard.press("Enter");
        await expect(toolSummary).toBeFocused();
        await expect(tools).toHaveAttribute("open", "");
        expect(
            await toolSummary.evaluate((summary) =>
                summary.matches(":focus-visible"),
            ),
        ).toBe(true);
        const switcher = tools.locator(".calendar-tool-switcher");
        await expect(switcher.locator("button[aria-pressed][aria-controls]")).toHaveCount(5);
        const moreActions = tools.locator(".calendar-tool-switcher + .more-actions");
        const moreActionsSummary = moreActions.locator(":scope > summary");
        await expect(moreActionsSummary).toHaveAccessibleName("Weitere Aktionen");
        await expect(moreActions).not.toHaveAttribute("open");
        await moreActionsSummary.focus();
        await page.keyboard.press("Enter");
        await expect(moreActions).toHaveAttribute("open", "");
        await expect(moreActionsSummary).toBeFocused();
        const jsonCalendar = moreActions.getByRole("button", {name: "Kalender per JSON bearbeiten", exact: true});
        await expect(jsonCalendar).toHaveAttribute("aria-haspopup", "dialog");
        await jsonCalendar.click();
        const jsonDialog = page.getByRole("dialog", {name: "Kalender per JSON bearbeiten", exact: true});
        const jsonScope = jsonDialog.getByRole("combobox", {name: "Kalenderbereich", exact: true});
        await expect(jsonScope).toHaveValue("personal");
        await expect(jsonScope.getByRole("option", {name: "Plattformtermine", exact: true})).toHaveCount(0);
        await page.keyboard.press("Escape");
        await expect(jsonDialog).toHaveCount(0);
        await expect(jsonCalendar).toBeFocused();
        await page.keyboard.press("Escape");
        await expect(moreActions).not.toHaveAttribute("open");
        await expect(moreActionsSummary).toBeFocused();
        await expect(tools).toHaveAttribute("open", "");
        const subscribe = switcher.getByRole("button", {name: "Kalender abonnieren", exact: true});
        await subscribe.focus();
        await page.keyboard.press("Space");
        await expect(subscribe).toBeFocused();
        await expect(subscribe).toHaveAttribute("aria-pressed", "true");
        await expect(tools.locator(".calendar-tool-pane:visible")).toHaveCount(1);

        for (const language of ["en", "de"]) {
            await selectPortalPreference(page, "language", language);
            const courseButton = tools.getByRole("button", {
                name: language === "de" ? "Kurskalender öffnen" : "Open course calendar",
                exact: true,
            });
            const toolTexts = language === "de" ? [
                ["Kalender abonnieren", "Kalenderadresse erstellen"],
                ["Kalenderdatei exportieren", "ICS-Datei herunterladen"],
                ["Unterrichtsplan offline bereithalten", "Unterrichtsplan für offline speichern"],
            ] : [
                ["Subscribe to your calendar", "Create calendar address"],
                ["Export calendar file", "Download ICS file"],
                ["Keep your teaching schedule offline", "Save teaching schedule offline"],
            ];
            for (const theme of ["dark", "light"]) {
                await selectPortalPreference(page, "theme", theme);
                await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
                if (!(await tools.evaluate((el) => (el as HTMLDetailsElement).open))) {
                    await toolSummary.click();
                }
                for (const width of [390, 768, 1280, 1920]) {
                    await page.setViewportSize({width, height: 900});
                    for (const [tool, action] of toolTexts) {
                        const category = switcher.getByRole("button", {name: tool, exact: true});
                        await category.click();
                        await expect(category).toHaveAttribute("aria-pressed", "true");
                        await expect(tools.locator(".calendar-tool-pane:visible")).toHaveCount(1);
                        const bounds = await page.locator(
                            ".calendar-toolbar, .calendar-tools, .calendar-tool-pane:visible",
                        ).evaluateAll((elements) => elements.map((element) => {
                            const {x, right, y, bottom} = element.getBoundingClientRect();
                            return {x, right, y, bottom};
                        }));
                        expect(bounds).toHaveLength(3);
                        expect(bounds[0]!.bottom).toBeLessThanOrEqual(bounds[1]!.y + 1);
                        for (const box of bounds) {
                            expect(box.x).toBeGreaterThanOrEqual(0);
                            expect(box.right).toBeLessThanOrEqual(width + 1);
                        }
                        await tools.getByRole("button", {name: action, exact: true}).click({trial: true});
                    }
                    await courseButton.click({trial: true});
                }
            }
        }
        // The secondary action opens the other calendar and becomes the return action.
        await tools
            .getByRole("button", {name: "Kurskalender öffnen", exact: true})
            .click();
        await expect(
            page.getByRole("heading", {name: "Kurskalender", exact: true}),
        ).toBeVisible();
        await tools
            .getByRole("button", {name: "Privaten Kalender öffnen", exact: true})
            .click();
        await expect(
            page.getByRole("heading", {name: "Kalender", exact: true}),
        ).toBeVisible();
        await expect(
            page.locator(".fc-event").filter({hasText: "PRIVATE APPOINTMENT"}),
        ).toBeVisible();
        await subscribe.click();
        await page
            .getByRole("button", {name: "Kalenderadresse erstellen", exact: true})
            .click();
        const dialog = page.getByRole("dialog");
        await dialog
            .getByLabel("Name des Kalenderabos", {exact: true})
            .fill("Fictional Google calendar");
        await expect(
            dialog.getByRole("checkbox", {
                name: "Auch meine privaten Termine ausdrücklich freigeben",
                exact: true,
            }),
        ).not.toBeChecked();
        await dialog
            .getByRole("button", {
                name: "Neue geheime Adresse bestätigen",
                exact: true,
            })
            .click();
        const address = page.getByLabel("Geheime Kalenderadresse", {exact: true});
        await expect(address).toHaveAttribute("type", "password");
        expect(
            (await address.inputValue()).includes(
                "/functions/v1/calendar-feed?token=",
            ),
        ).toBe(true);
        await page.reload();
        await page.getByText("Kalenderfunktionen", {exact: true}).click();
        await page.getByText("Kalender abonnieren", {exact: true}).click();
        await expect(
            page.getByText("Fictional Google calendar", {exact: true}),
        ).toBeVisible();
        await expect(
            page.getByLabel("Geheime Kalenderadresse", {exact: true}),
        ).toHaveCount(0);
        await page
            .getByRole("button", {name: "Adresse widerrufen", exact: true})
            .click();
        await expect(page.getByText("Widerrufen", {exact: true})).toBeVisible();
        await page
            .getByText("Unterrichtsplan offline bereithalten", {exact: true})
            .click();
        await page
            .getByRole("button", {
                name: "Unterrichtsplan für offline speichern",
                exact: true,
            })
            .click();
        await expect(
            page.getByText("Die reduzierte Offline-Vorschau wurde gespeichert.", {
                exact: true,
            }),
        ).toBeVisible();
        const readSnapshot = () =>
            page.evaluate(
                () =>
                    new Promise<unknown>((resolve, reject) => {
                        const open = indexedDB.open("luminovia-offline-schedule");
                        open.onerror = reject;
                        open.onsuccess = () => {
                            const database = open.result,
                                request = database
                                    .transaction("snapshot")
                                    .objectStore("snapshot")
                                    .get("current");
                            request.onsuccess = () => {
                                database.close();
                                resolve(request.result);
                            };
                        };
                    }),
            );
        const snapshot = (await readSnapshot()) as { items: { title: string }[] };
        expect(snapshot.items[0].title).toBe("Fictional offline teaching");
        expect(JSON.stringify(snapshot)).not.toContain("PRIVATE");
        expect(JSON.stringify(snapshot)).not.toContain("https://");
        await page.context().setOffline(true);
        await expect(
            page.getByRole("button", {
                name: "Unterrichtsplan für offline speichern",
                exact: true,
            }),
        ).toBeDisabled();
        await expect(
            page.getByText(/Gespeicherte Vorschau: Änderungen und Absagen/),
        ).toBeVisible();
        await page.context().setOffline(false);
        await signOut(page);
        await expect(page).toHaveURL(/\/login$/);
        await expect.poll(async () => Boolean(await readSnapshot())).toBe(false);
    } finally {
        await page.context().setOffline(false);
        await checked(
            service.from("notifications").delete().eq("user_id", owner.id),
        );
        await checked(
            service.from("personal_events").delete().eq("id", privateEvent),
        );
        await checked(
            service.from("assignment_sessions").delete().eq("id", assignment),
        );
        await checked(service.from("job_claims").delete().eq("id", claim));
        await checked(service.from("jobs").delete().eq("id", job));
        await checked(service.from("course_runs").delete().eq("id", run));
        await checked(service.from("course_templates").delete().eq("id", template));
        await checked(
            service.from("organisations").delete().eq("id", organisation),
        );
        await checked(
            service.from("audit_events").delete().eq("actor_id", owner.id),
        );
        await checked(service.auth.admin.deleteUser(owner.id));
    }
});
