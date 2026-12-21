import { selectPortalPreference } from "./helpers/preferences";
import {expect, test} from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import {randomUUID} from "node:crypto";
import {DateTime} from "luxon";
import {readFile} from "node:fs/promises";
import {actor, adminLogin, api, checked, login,} from "./helpers/accounts-support";

test.skip(
    process.env.PORTAL_TEST_MODE !== "1",
    "Global calendar fixtures require the canonical disposable stack.",
);
test("password-only authentication global publication, descriptions/HTTPS links, draft withdrawal and archive/recover stay connected", async ({
                                                                                                                                                  page,
                                                                                                                                                  browser,
                                                                                                                                                  context,
                                                                                                                                              }, testInfo) => {
    test.setTimeout(120000);
    const admin = await actor("Fictional global calendar admin", "admin"),
        // Participant-only accounts no longer have portal access; use an active
        // non-management account to exercise the public published-event view.
        reader = await actor("Fictional global calendar reader", "lecturer"),
        service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!),
        prefix = `Calendar-${randomUUID().slice(0, 8)}`,
        title = `${prefix} initial`,
        revised = `${prefix} revised`,
        description = "Fictional <script> lesson description stays text.";
    const viewerContext = await browser.newContext(),
        viewer = await viewerContext.newPage();
    // Keep both ends inside the current Berlin day so the day view has a single
    // rendered entry even when acceptance runs close to midnight.
    const calendarDay = new Intl.DateTimeFormat("sv-SE", {
        timeZone: "Europe/Berlin",
        dateStyle: "short",
    }).format(new Date());
    const eventDate = new Date(`${calendarDay}T10:00:00Z`);
    const eventEnd = new Date(eventDate.getTime() + 2 * 60 * 60 * 1000),
        day = `${eventDate.getUTCFullYear()}-${String(eventDate.getUTCMonth() + 1).padStart(2, "0")}-${String(eventDate.getUTCDate()).padStart(2, "0")}`,
        start = eventDate.toISOString().slice(0, 16),
        end = eventEnd.toISOString().slice(0, 16);
    try {
        await adminLogin(page, admin);
        await page.goto("/calendar");
        await page.locator(".calendar-tools > summary").filter({hasText: /^(Kalenderfunktionen|Calendar tools)$/}).click();
        await page.getByRole("button", {name: /^(Kurskalender öffnen|Open course calendar)$/}).click();
        const management = page.getByRole("region", {
            name: /^(Globale Termine verwalten|Manage global events)$/,
        });
        await management
            .getByRole("button", {name: "Globalen Termin erstellen", exact: true})
            .click();
        let dialog = page.getByRole("dialog");
        await dialog.getByLabel("Titel", {exact: true}).fill(title);
        await dialog.getByLabel("Beschreibung", {exact: true}).fill(description);
        await dialog
            .getByLabel("HTTPS-Link (optional)", {exact: true})
            .fill("https://example.invalid/lesson");
        await dialog.getByLabel("Beginn", {exact: true}).fill(start);
        await dialog.getByLabel("Ende", {exact: true}).fill(end);
        await dialog.getByLabel("Zeitzone", {exact: true}).fill("UTC");
        await dialog
            .getByRole("button", {name: "Als Entwurf speichern", exact: true})
            .click();
        await expect(dialog).toBeHidden();
        let row = management
            .getByRole("article")
            .filter({has: page.getByRole("heading", {name: title, exact: true})});
        await expect(row.getByText(/^(Entwurf|Draft)$/)).toBeVisible();
        await selectPortalPreference(page, "language", "en");
        await row.getByRole("button", {name: "Edit draft", exact: true}).click();
        await expect(dialog.getByLabel("Title", {exact: true})).toHaveValue(title);
        await page.keyboard.press("Escape");
        await expect(dialog).toBeHidden();
        await selectPortalPreference(page, "language", "de");
        await login(viewer, reader.email);
        await viewer.goto("/calendar");
        await viewer.locator(".calendar-tools > summary").filter({hasText: /^(Kalenderfunktionen|Calendar tools)$/}).click();
        await viewer.getByRole("button", {name: /^(Kurskalender öffnen|Open course calendar)$/}).click();
        await expect(viewer.locator(".global-event-public-status>p")).toBeVisible();
        await expect(viewer.getByText(title, {exact: true})).toHaveCount(0);
        await expect(
            viewer.getByRole("region", {name: "Globale Termine verwalten"}),
        ).toHaveCount(0);
        await row
            .getByRole("button", {name: "Veröffentlichen", exact: true})
            .click();
        await expect(
            row.getByText("Veröffentlicht", {exact: true}),
        ).toBeVisible();
        await viewer.reload();
        await viewer.locator(".calendar-tools > summary").filter({hasText: /^(Kalenderfunktionen|Calendar tools)$/}).click();
        await viewer.getByRole("button", {name: /^(Kurskalender öffnen|Open course calendar)$/}).click();
        await viewer
            .locator(".calendar-panel")
            .getByText(title, {exact: true})
            .click();
        const details = viewer.getByRole("dialog");
        await expect(details.getByText(description, {exact: true})).toBeVisible();
        expect(await details.locator("script").count()).toBe(0);
        await expect(
            details.getByRole("link", {
                name: "Weiterführenden Link öffnen",
                exact: true,
            }),
        ).toHaveAttribute("href", "https://example.invalid/lesson");
        await expect(details.getByRole("button", {
            name: "Kalendereintrag herunterladen (.ics)",
            exact: true,
        })).toBeVisible();
        await viewer.keyboard.press("Escape");
        await expect(details).toBeHidden();
        await selectPortalPreference(viewer, "language", "en");
        await selectPortalPreference(viewer, "theme", "dark");
        await viewer.locator(".calendar-panel").getByText(title, {exact: true}).click();
        await expect(
            details.getByRole("link", {name: "Open related link", exact: true}),
        ).toHaveAttribute("rel", "noopener noreferrer");
        const [download] = await Promise.all([
            viewer.waitForEvent("download"),
            details.getByRole("button", {name: "Download calendar event (.ics)", exact: true}).click(),
        ]);
        expect(download.suggestedFilename()).toBe("luminovia-event.ics");
        const content = await readFile((await download.path())!, "utf8");
        const date = day.replaceAll("-", ""),
            startTime = eventDate.toISOString().slice(11, 16).replace(":", ""),
            endDate = end.slice(0, 10).replaceAll("-", ""),
            endTime = eventEnd.toISOString().slice(11, 16).replace(":", "");
        expect(content).toContain(`DTSTART:${date}T${startTime}00Z\r\n`);
        expect(content).toContain(`DTEND:${endDate}T${endTime}00Z\r\n`);
        expect(content).toContain(`SUMMARY:${title}\r\n`);
        expect(content).not.toContain(description);
        expect(content).not.toContain("https://example.invalid/lesson");
        await viewer.evaluate(() => document.fonts.ready);
        const report = await new AxeBuilder({page: viewer})
            .withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"])
            .analyze();
        expect(
            report.violations.map((v) => ({
                id: v.id,
                targets: v.nodes.map((n) => n.target),
            })),
        ).toEqual([]);
        expect(
            await viewer.evaluate(
                () => document.documentElement.scrollWidth <= innerWidth,
            ),
        ).toBe(true);
        await viewer.screenshot({
            path: testInfo.outputPath("global-calendar.png"),
            fullPage: true,
        });
        await row
            .getByRole("button", {name: "Entwurf bearbeiten", exact: true})
            .click();
        dialog = page.getByRole("dialog");
        await dialog.getByLabel("Titel", {exact: true}).fill(revised);
        await context.setOffline(true);
        await expect(
            dialog.getByRole("button", {
                name: "Als Entwurf speichern",
                exact: true,
            }),
        ).toBeDisabled();
        await context.setOffline(false);
        await dialog
            .getByRole("button", {name: "Als Entwurf speichern", exact: true})
            .click();
        await expect(dialog).toBeHidden();
        row = management.getByRole("article").filter({
            has: page.getByRole("heading", {name: revised, exact: true}),
        });
        await expect(row.getByText("Entwurf", {exact: true})).toBeVisible();
        await viewer.reload();
        await viewer.locator(".calendar-tools > summary").filter({hasText: /^(Kalenderfunktionen|Calendar tools)$/}).click();
        await viewer.getByRole("button", {name: /^(Kurskalender öffnen|Open course calendar)$/}).click();
        await expect(viewer.locator(".global-event-public-status>p")).toBeVisible();
        await expect(viewer.getByText(title, {exact: true})).toHaveCount(0);
        await expect(viewer.getByText(revised, {exact: true})).toHaveCount(0);
        await row.getByRole("button", {name: "Archivieren", exact: true}).click();
        await expect(row.getByText("Archiviert", {exact: true})).toBeVisible();
        await row
            .getByRole("button", {
                name: "Als Entwurf wiederherstellen",
                exact: true,
            })
            .click();
        await expect(row.getByText("Entwurf", {exact: true})).toBeVisible();
        await row
            .getByRole("button", {name: "Veröffentlichen", exact: true})
            .click();
        await expect(
            row.getByText("Veröffentlicht", {exact: true}),
        ).toBeVisible();
        await row
            .getByRole("button", {
                name: "Veröffentlichung zurücknehmen",
                exact: true,
            })
            .click();
        await expect(row.getByText("Entwurf", {exact: true})).toBeVisible();
    } finally {
        await context.setOffline(false);
        await viewerContext.close();
        const own = await checked(
            service.from("global_events").select("id").like("title", `${prefix}%`),
            {requireData: true},
        );
        if (own.length)
            await checked(
                service
                    .from("global_events")
                    .delete()
                    .in(
                        "id",
                        own.map((e) => e.id),
                    ),
            );
        for (const user of [admin, reader]) {
            await checked(
                service.from("audit_events").delete().eq("actor_id", user.id),
            );
            await checked(service.auth.admin.deleteUser(user.id));
        }
    }
});

test("global calendar only transfers published course sessions in the visible range", async ({page}) => {
    const admin = await actor("Fictional calendar range administrator", "admin");
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const [template, published, draft, archived, organisation, topic] = Array.from({length: 6}, randomUUID);
    const title = `Fictional range course ${template.slice(0, 8)}`;
    const topicLabel = `Fiktives Kalenderthema ${topic.slice(0, 8)}`;
    // Match the calendar's Berlin day even when UTC is still on the previous date.
    const calendarDay = DateTime.now().setZone("Europe/Berlin").startOf("day");
    const session = (course_run_id: string, offsetDays: number) => {
        const start = calendarDay.plus({days: offsetDays, hours: 12}).toJSDate();
        return {
            id: randomUUID(),
            course_run_id,
            starts_at: start.toISOString(),
            ends_at: new Date(start.getTime() + 60 * 60 * 1000).toISOString(),
        };
    };
    const current = session(published, 0);
    await checked(service.from("course_templates").insert({id: template, title}));
    try {
        await checked(service.from("organisations").insert({id: organisation, name: "Fictional calendar range company"}));
        await checked(service.from("topics").insert({
            id: topic,
            label_de: topicLabel,
            kind: "topic",
            label_en: "Fictional calendar topic",
        }));
        await checked(service.from("course_template_topics").insert({template_id: template, topic_id: topic}));
        await checked(service.from("course_runs").insert([
            {id: published, template_id: template, organisation_id: organisation, published: true, archived_at: null},
            {id: draft, template_id: template, published: false, archived_at: null},
            {id: archived, template_id: template, published: true, archived_at: new Date().toISOString()},
        ]));
        await checked(service.from("course_sessions").insert([
            current,
            session(published, -180),
            session(published, 180),
            session(draft, 0),
            session(archived, 0),
        ]));
        await adminLogin(page, admin);
        await page.goto("/calendar");
        await page.getByRole("group", {name: "Kalenderansicht"}).getByRole("button", {name: "Tag", exact: true}).click();
        const broadReads: string[] = [];
        page.on("request", (request) => {
            const path = new URL(request.url()).pathname;
            if (/\/rest\/v1\/(?:course_templates|organisations|topics)$/.test(path))
                broadReads.push(path);
        });
        const courses = page.waitForResponse((response) =>
            new URL(response.url()).pathname.endsWith("/rest/v1/rpc/calendar_course_runs") &&
            response.request().method() === "POST",
        );
        await page.locator(".calendar-tools > summary").filter({hasText: /^(Kalenderfunktionen|Calendar tools)$/}).click();
        await page.getByRole("button", {name: /^(Kurskalender öffnen|Open course calendar)$/}).click();
        const response = await courses;
        expect(response.ok()).toBe(true);
        const body = response.request().postDataJSON() as {
            p_from?: string;
            p_to?: string;
            p_after_id?: string | null;
        };
        expect(Date.parse(body.p_from ?? "")).toBeLessThan(Date.parse(current.ends_at));
        expect(Date.parse(body.p_to ?? "")).toBeGreaterThan(Date.parse(current.starts_at));
        expect(body.p_after_id ?? null).toBeNull();
        const scopedRows = (await response.json()).items.filter(
            (row: {template_id: string}) => row.template_id === template,
        );
        expect(scopedRows).toEqual([expect.objectContaining({
            id: published,
            organisations: {name: "Fictional calendar range company"},
            course_templates: {
                title,
                course_template_topics: [{
                    topics: {id: topic, label_de: topicLabel, label_en: "Fictional calendar topic"},
                }],
            },
            course_sessions: [expect.objectContaining({id: current.id})],
        })]);
        await expect(page.locator(".calendar-panel").getByText(title, {exact: true})).toBeVisible();
        expect(broadReads).toEqual([]);
    } finally {
        await checked(service.from("course_sessions").delete().in("course_run_id", [published, draft, archived]));
        await checked(service.from("course_runs").delete().in("id", [published, draft, archived]));
        await checked(service.from("course_templates").delete().eq("id", template));
        await checked(service.from("topics").delete().eq("id", topic));
        await checked(service.from("organisations").delete().eq("id", organisation));
        await checked(service.auth.admin.deleteUser(admin.id));
    }
});
