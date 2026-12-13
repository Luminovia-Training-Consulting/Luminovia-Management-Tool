/**
 * Browser workflows for the company directory, course templates and safe unpublished copies.
 * Rendered workflows are checked in isolation; this does not replace manual device/platform acceptance.
 */
import {expect, type Page, test} from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import {actor, assertPasswordOnly, bookableLecturer, login, seedCompanyBookingRequirements} from "./helpers/accounts-support";
import {createClient} from "@supabase/supabase-js";
import {randomUUID} from "node:crypto";
import {DateTime} from "luxon";

test.skip(
    process.env.PORTAL_TEST_MODE !== "1",
    "Operations workflows run only through the isolated ./portal test command.",
);

/** Creates the local fixture client within this module's explicit test-target boundaries. */
function api(key: string) {
    const url = process.env.SUPABASE_URL!;
    if (!["localhost", "127.0.0.1", "[::1]"].includes(new URL(url).hostname))
        throw new Error("Operations tests require loopback fixtures.");
    return createClient(url, key, {
        auth: {persistSession: false, autoRefreshToken: false},
    });
}

/** Checks the rendered state with axe; this does not replace manual accessibility acceptance. */
async function a11y(page: Page) {
    await page.evaluate(() => document.fonts.ready);
    const scan = await new AxeBuilder({page})
        .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
        .analyze();
    expect(
        scan.violations.map((item) => ({
            id: item.id,
            nodes: item.nodes.map((node) => ({
                target: node.target,
                summary: node.failureSummary,
            })),
        })),
    ).toEqual([]);
}

test("readonly course overview is accessible and private client directory is denied", async ({
                                                                                                      page,
                                                                                                  }, testInfo) => {
    const lecturer = await actor("Fictional operations catalogue lecturer", "lecturer");
    await login(page, lecturer.email);
    await page.goto("/courses");
    await expect(
        page.getByRole("heading", {name: "Meine Kurse", exact: true}),
    ).toBeVisible();
    const catalogue = page.getByRole("region", {name: "Kursübersicht", exact: true});
    await expect(catalogue.getByRole("button", {name: "Aufträge", exact: true})).toHaveCount(0);
    const search = catalogue.getByRole("searchbox", {name: "Suchen", exact: true});
    const filters = catalogue.locator("summary");
    await expect(search).toBeVisible();
    await expect(filters).toBeVisible();
    const searchBox = (await search.boundingBox())!;
    const filterBox = (await filters.boundingBox())!;
    // Keep the search and optional filters on one control row at both tested viewport sizes.
    expect(Math.abs(searchBox.y + searchBox.height - filterBox.y - filterBox.height)).toBeLessThan(2);
    await filters.press("Enter");
    const period = catalogue.getByRole("combobox", {name: "Kurse nach Zeitraum filtern"});
    await expect(period).toBeVisible();
    await period.press("Escape");
    await expect(period).toBeHidden();
    await expect(filters).toBeFocused();
    await a11y(page);
    expect(
        await page.evaluate(
            () =>
                document.documentElement.scrollWidth <=
                document.documentElement.clientWidth,
        ),
    ).toBe(true);
    await page.screenshot({
        path: `.local/screenshots/${testInfo.project.name}-courses.png`,
        fullPage: true,
    });
    await page.goto("/clients");
    await expect(page).toHaveURL(/\/clients$/);
    await expect(page.getByRole("heading", {name: "Diese Seite wurde nicht gefunden.", exact: true})).toBeFocused();
    await expect(page.getByRole("heading", {name: "Unternehmen", exact: true})).toHaveCount(0);
});
test("admin persists private customer/contact, course template/run and safe unpublished copy through real UI", async ({
                                                                                                                          page,
                                                                                                                      }, testInfo) => {
    test.setTimeout(100000);
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const email = `operations-ui-${randomUUID()}@example.invalid`;
    const created = await service.auth.admin.createUser({
        email,
        password: process.env.E2E_PASSWORD!,
        email_confirm: true,
    });
    expect(created.error).toBeNull();
    const profile = await service.from("profiles").update({locale: "de"}).eq("id", created.data.user!.id);
    expect(profile.error).toBeNull();
    const role = await service
        .from("user_roles")
        .insert({user_id: created.data.user!.id, role: "admin"});
    expect(role.error).toBeNull();
    const client = api(process.env.SUPABASE_ANON_KEY!);
    expect(
        (
            await client.auth.signInWithPassword({
                email,
                password: process.env.E2E_PASSWORD!,
            })
        ).error,
    ).toBeNull();
    await assertPasswordOnly(client);
    await login(page, email);
    const suffix = randomUUID().slice(0, 8);
    const company = `Fiktive Akademie ${suffix}`;
    const title = `Linux Kurs ${suffix}`;
    const note = `Private contact note ${suffix}`;
    await page.goto("/clients");
    await page
        .getByRole("button", {name: "Organisation anlegen", exact: true})
        .click();
    let dialog = page.getByRole("dialog");
    await dialog.getByLabel("Name", {exact: true}).fill(company);
    await dialog.getByLabel("Land", {exact: true}).fill("DE");
    await dialog.getByLabel("Ort", {exact: true}).fill("Fiktivstadt");
    await dialog.getByLabel("Branche", {exact: true}).fill("Training");
    await dialog.getByLabel("Interne Notizen", {exact: true}).fill(note);
    await dialog.getByRole("button", {name: "Speichern", exact: true}).click();
    await expect(dialog).toBeHidden();
    await expect(
        page.getByRole("heading", {name: company, exact: true}),
    ).toBeVisible();
    await page
        .getByRole("button", {name: "Kontakt hinzufügen", exact: true})
        .click();
    dialog = page.getByRole("dialog");
    await dialog.getByLabel("Name", {exact: true}).fill("Fiktive Kursplanung");
    await dialog
        .getByLabel("Geschäftliche E-Mail", {exact: true})
        .fill("contact@example.invalid");
    await dialog.getByLabel("Telefon", {exact: true}).fill("+490000000");
    await dialog.getByLabel("Kontaktnotizen", {exact: true}).fill(note);
    await dialog.getByRole("button", {name: "Speichern", exact: true}).click();
    await expect(dialog).toBeHidden();
    await page.reload();
    // Selection is view state; reselect the saved organisation after the document
    // reload before asserting that its private data was persisted by the server.
    await page.getByRole("button", {name: company, exact: true}).click();
    await expect(page.getByText(note, {exact: true}).first()).toBeVisible();
    await expect(
        page.getByRole("heading", {name: "Fiktive Kursplanung", exact: true}),
    ).toBeVisible();
    await a11y(page);
    await page.screenshot({
        path: `.local/screenshots/${testInfo.project.name}-clients.png`,
        fullPage: true,
    });
    await page.goto("/courses");
    await page
        .getByRole("button", {name: "Kurs anlegen", exact: true})
        .click();
    dialog = page.getByRole("dialog");
    const optionalContent = dialog.getByText(
        "Beschreibung, Lehrplan und Voraussetzungen (optional)",
        {exact: true},
    );
    await expect(dialog.getByLabel("Beschreibung", {exact: true})).toBeHidden();
    await dialog.getByRole("button", {name: "Weiter", exact: true}).click();
    await expect(dialog.getByLabel("Titel", {exact: true})).toBeFocused();
    await dialog.getByLabel("Titel", {exact: true}).fill(title);
    await dialog.getByRole("button", {name: "Weiter", exact: true}).click();
    await expect(dialog.getByRole("heading", {name: "Durchführung", exact: true})).toBeVisible();
    await dialog.getByRole("button", {name: "Zurück", exact: true}).click();
    await optionalContent.press("Enter");
    const description = dialog.getByLabel("Beschreibung", {exact: true});
    await description.fill("a".repeat(12001));
    await optionalContent.click();
    await dialog.getByRole("button", {name: "Weiter", exact: true}).click();
    await expect(description).toBeFocused();
    await expect(description).toHaveAttribute("aria-invalid", "true");
    await dialog
        .getByLabel("Beschreibung", {exact: true})
        .fill("Fiktiver Kurs für die tatsächliche Browserprüfung.");
    await dialog
        .getByLabel("Lehrplan", {exact: true})
        .fill("Shell, Rechte und Prozesse. <script>alert(1)</script>");
    await dialog
        .getByLabel("Voraussetzungen", {exact: true})
        .fill("Linux Grundlagen");
    await optionalContent.click();
    await expect(dialog.getByLabel("Lehrplan", {exact: true})).toBeHidden();
    await dialog.getByText(/Themen, Tools und Programmiersprachen/).press("Enter");
    await dialog.getByRole("searchbox").fill("Linux");
    await dialog.getByRole("checkbox", {name: "Linux", exact: true}).check();
    await dialog.getByRole("button", {name: "Als Vorlage speichern", exact: true}).click();
    await expect(dialog).toBeHidden();
    const savedTemplate = await service.from("course_templates")
        .select("description,syllabus,prerequisites").eq("title", title).single();
    expect(savedTemplate.error).toBeNull();
    expect(savedTemplate.data).toMatchObject({
        description: "Fiktiver Kurs für die tatsächliche Browserprüfung.",
        syllabus: "Shell, Rechte und Prozesse. <script>alert(1)</script>",
        prerequisites: "Linux Grundlagen",
    });
    await page.getByRole("button", {name: "Vorlagen", exact: true}).click();
    // The shared Acceptance catalogue can put this title after the first page.
    await page.getByLabel("Suchen", {exact: true}).fill(title);
    const templateCard = page.locator("article").filter({
        has: page.getByRole("heading", {name: title, exact: true}),
    });
    await expect(templateCard).toBeVisible();
    await templateCard
        .getByRole("button", {name: "Aus Vorlage erstellen", exact: true})
        .click();
    dialog = page.getByRole("dialog", {name: "Kurs- und Auftragsassistent starten", exact: true});
    await expect(
        dialog.getByLabel("Kursvorlage", {exact: true}).locator("option:checked"),
    ).toHaveText(title);
    await dialog
        .getByLabel("Organisation", {exact: true})
        .selectOption({label: company});
    await dialog.getByRole("button", {name: "Weiter", exact: true}).click();
    await dialog
        .getByLabel("Ort / Zugangslink", {exact: true})
        .fill("Fiktiver Schulungsraum");
    await dialog.getByRole("button", {name: "Weiter", exact: true}).click();
    const first = DateTime.now()
        .setZone("Europe/Berlin")
        .plus({days: 100})
        .set({hour: 9, minute: 0, second: 0, millisecond: 0});
    await dialog
        .getByLabel("Beginn 1", {exact: true})
        .fill(first.toFormat("yyyy-MM-dd'T'HH:mm"));
    await dialog
        .getByLabel("Ende 1", {exact: true})
        .fill(first.plus({hours: 5}).toFormat("yyyy-MM-dd'T'HH:mm"));
    await dialog
        .getByRole("button", {name: "Termin ergänzen", exact: true})
        .click();
    await dialog
        .getByLabel("Beginn 2", {exact: true})
        .fill(first.plus({days: 1}).toFormat("yyyy-MM-dd'T'HH:mm"));
    await dialog
        .getByLabel("Ende 2", {exact: true})
        .fill(first.plus({days: 1, hours: 5}).toFormat("yyyy-MM-dd'T'HH:mm"));
    await dialog.getByRole("button", {name: "Weiter", exact: true}).click();
    await expect(dialog.getByRole("group", {name: "Prüfen und speichern"})).toBeVisible();
    await dialog.getByRole("button", {name: "Entwurf speichern", exact: true}).click();
    await expect(dialog).toBeHidden();
    dialog = page.getByRole("dialog", {name: title, exact: true});
    const courseDescription = dialog.getByRole("region", {name: "Kursbeschreibung", exact: true});
    await expect(courseDescription).toBeVisible();
    let card = page
        .locator("article[data-course-run]")
        .filter({has: page.getByRole("heading", {name: title, exact: true})});
    const syllabus = courseDescription.getByText("Shell, Rechte und Prozesse. <script>alert(1)</script>", {
        exact: true,
    });
    await expect(syllabus).toBeHidden();
    await courseDescription.locator("summary").filter({hasText: /^Lehrplan$/}).click();
    await expect(syllabus).toBeVisible();
    expect(await dialog.locator("script").count()).toBe(0);
    const timeline = dialog.getByRole("region", {name: "Kurszeitleiste"});
    await expect(timeline.getByText("Kurs angelegt", {exact: true})).toBeVisible();
    const sessions = timeline.getByRole("listitem").filter({
        hasNotText: "Kurs angelegt",
    });
    await expect(sessions).toHaveCount(2);
    const endDates = await sessions.locator("time").evaluateAll((dates) =>
        dates.map((date) => Date.parse(date.getAttribute("datetime") ?? "")),
    );
    expect(endDates).toEqual([
        first.plus({hours: 5}).toMillis(),
        first.plus({days: 1, hours: 5}).toMillis(),
    ]);
    await dialog.getByRole("button", {name: "Schließen", exact: true}).click();
    await expect(card).toHaveCount(1);
    await card.locator("summary").getByText("Weitere Aktionen", {exact: true}).click();
    await card
        .getByRole("button", {name: "Sicher kopieren", exact: true})
        .click();
    dialog = page.getByRole("dialog");
    await expect(dialog).toContainText(
        "Der neue Kurs bleibt ein Entwurf. Meeting-Links, Zugangsdaten und bisherige Nachweise werden nicht übernommen.",
    );
    const createCopy = dialog.getByRole("button", {name: "Kursentwurf erstellen", exact: true});
    await expect(createCopy).toBeDisabled();
    await dialog.getByRole("button", {name: "Kurskopie prüfen", exact: true}).click();
    const planned = dialog.getByRole("region", {name: "Vorgesehene Termine"});
    await expect(planned.getByRole("listitem")).toHaveCount(2);
    await createCopy.click();
    const editor = page.getByRole("dialog", {name: "Bearbeiten", exact: true});
    await expect(editor).toBeVisible();
    const copyId = new URL(page.url()).searchParams.get("editRun");
    expect(copyId).toMatch(/^[0-9a-f-]{36}$/);
    const savedCopy = await service.from("course_runs")
        .select("published,time_zone,course_sessions(starts_at,ends_at),jobs(id),course_enrolments(user_id)")
        .eq("id", copyId!).single();
    expect(savedCopy.error).toBeNull();
    expect(savedCopy.data).toMatchObject({
        published: false,
        time_zone: "Europe/Berlin",
        jobs: [],
        course_enrolments: [],
    });
    expect(savedCopy.data?.course_sessions.map(({starts_at, ends_at}) => [
        Date.parse(starts_at),
        Date.parse(ends_at),
    ]).sort(([left], [right]) => left - right)).toEqual([
        [first.toMillis(), first.plus({hours: 5}).toMillis()],
        [first.plus({days: 1}).toMillis(), first.plus({days: 1, hours: 5}).toMillis()],
    ]);
    await page.reload();
    await expect(editor).toBeVisible();
    await editor.getByRole("button", {name: "Schließen", exact: true}).click();
    await expect(editor).toBeHidden();
    const copiedDetail = page.getByRole("dialog", {name: title, exact: true});
    await expect(copiedDetail).toBeVisible();
    await copiedDetail.getByRole("button", {name: "Schließen", exact: true}).click();
    await expect(copiedDetail).toBeHidden();
    await page.getByLabel("Suchen", {exact: true}).fill(title);
    await expect(card).toHaveCount(2);
    await page.reload();
    await page.getByLabel("Suchen", {exact: true}).fill(title);
    card = page
        .locator("article[data-course-run]")
        .filter({has: page.getByRole("heading", {name: title, exact: true})});
    await expect(card).toHaveCount(2);
    await expect(card.filter({hasText: "Entwurf"})).toHaveCount(2);
    await a11y(page);
});
test("course editor publishes and withdraws the linked marketplace offer", async ({page}) => {
    const admin = await actor("Fictional marketplace course admin", "admin");
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const [organisation, template, run, courseSlot, job] = Array.from({length: 5}, randomUUID);
    const title = "Fictional marketplace course " + run.slice(0, 8);
    const starts = DateTime.utc().plus({days: 120});
    const dates = {starts_at: starts.toISO(), ends_at: starts.plus({hours: 2}).toISO()};
    const write = async (table: string, row: object) => {
        const {error} = await service.from(table).insert(row);
        expect(error?.message).toBeUndefined();
    };
    await write("organisations", {id: organisation, name: "Fictional marketplace company"});
    await write("course_templates", {id: template, title});
    await write("course_runs", {id: run, template_id: template, organisation_id: organisation});
    await write("course_sessions", {id: courseSlot, course_run_id: run, ...dates});
    await write("jobs", {
        id: job, course_run_id: run, title, customer_name: "Fictional marketplace company",
        delivery_type: "online", status: "draft", currency: "EUR", amount: 100,
        total_amount: 100, rate_unit: "fixed_total", terms: "Fictional offer terms",
    });
    await write("job_sessions", {job_id: job, course_session_id: courseSlot, ...dates});

    await login(page, admin.email);
    const openEditor = async (status: string) => {
        await page.goto("/courses");
        await page.getByLabel("Suchen", {exact: true}).fill(title);
        const card = page.locator("article[data-course-run]").filter({
            has: page.getByRole("heading", {name: title, exact: true}),
        });
        await expect(card.getByText(status, {exact: true})).toBeVisible();
        await card.getByText("Weitere Aktionen", {exact: true}).click();
        await card.getByRole("button", {name: "Kursverwaltung öffnen", exact: true}).click();
        await page.getByRole("dialog").getByRole("button", {name: "Bearbeiten", exact: true}).click();
        return page.getByRole("dialog", {name: "Bearbeiten"});
    };
    let editor = await openEditor("Entwurf");
    await editor.getByRole("button", {name: "Ausschreibung prüfen"}).click();
    await page.getByRole("dialog", {name: "Ausschreibung prüfen"})
        .getByRole("button", {name: "In der Stellenbörse veröffentlichen"}).click();
    await expect.poll(async () => (await service.from("jobs").select("status").eq("id", job).single()).data?.status).toBe("published");
    await expect(editor).toBeHidden();
    editor = await openEditor("Offen");
    await editor.getByRole("button", {name: "Veröffentlichung zurücknehmen"}).click();
    await expect.poll(async () => (await service.from("jobs").select("status").eq("id", job).single()).data?.status).toBe("draft");
    await expect(editor).toBeHidden();
});

test("course workspace reviews and publishes a nonbillable company-only offer", async ({page, browser}, testInfo) => {
    test.setTimeout(90000);
    const admin = await actor("Fictional internal staffing admin", "admin");
    const teacher = await bookableLecturer("Fictional internal staffing lecturer");
    const outsider = await actor("Fictional external lecturer", "lecturer");
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const apiAs = async (email: string) => {
        const client = api(process.env.SUPABASE_ANON_KEY!);
        const authenticated = await client.auth.signInWithPassword({email, password: process.env.E2E_PASSWORD!});
        expect(authenticated.error).toBeNull();
        return client;
    };
    const [organisation, template, run] = Array.from({length: 3}, randomUUID);
    const title = "Fictional team course " + run.slice(0, 8);
    const starts = DateTime.utc().plus({days: 190});
    const write = async (table: string, row: object) => {
        const {error} = await service.from(table).insert(row);
        expect(error?.message).toBeUndefined();
    };
    await write("organisations", {id: organisation, name: title + " company"});
    seedCompanyBookingRequirements(admin.id, organisation);
    await write("course_templates", {id: template, title});
    await write("course_runs", {id: run, template_id: template, organisation_id: organisation});
    await write("course_sessions", {
        course_run_id: run, starts_at: starts.toISO(), ends_at: starts.plus({hours: 2}).toISO(),
    });
    const manager = await apiAs(admin.email);
    expect((await manager.rpc("set_company_lecturer", {
        p_organisation_id: organisation, p_lecturer_id: teacher.id, p_remove: false,
    })).error).toBeNull();

    await login(page, admin.email);
    await page.goto("/courses");
    await page.getByRole("searchbox", {name: "Suchen", exact: true}).fill(title);
    const card = page.getByRole("article").filter({has: page.getByRole("heading", {name: title, exact: true})});
    await card.getByRole("button", {name: "Kurs ansehen", exact: true}).click();
    const details = page.getByRole("dialog", {name: title, exact: true});
    await details.getByRole("link", {name: "Auftrag erstellen", exact: true}).click();
    const form = page.getByRole("dialog", {name: "Auftrag erstellen"});
    await form.getByRole("button", {name: "Weiter", exact: true}).click();
    await form.getByRole("checkbox", {name: "Nur für eigene Dozierende ausschreiben"}).check();
    await expect(form.getByLabel("Voller Auftragspreis gesamt")).toHaveCount(0);
    await form.getByRole("button", {name: "Weiter", exact: true}).click();
    await form.getByRole("button", {name: "Veröffentlichung prüfen", exact: true}).click();
    const review = page.getByRole("dialog", {name: "Ausschreibung prüfen"});
    await expect(review.getByText("Eigene Dozierende des Unternehmens", {exact: true})).toBeVisible();
    await expect(review.getByText("Kein Honorar und keine Rechnung im Portal", {exact: true})).toBeVisible();
    await expect(review.getByText(/Mindestens eine geeignete Lehrkraft/)).toBeVisible();
    await review.getByRole("button", {name: "Interne Ausschreibung veröffentlichen"}).click();
    await expect(form.getByText("Interne Ausschreibung veröffentlicht.", {exact: true})).toBeVisible();
    const saved = await service.from("jobs").select("id,status,company_internal")
        .eq("course_run_id", run).single();
    expect(saved.error).toBeNull();
    expect(saved.data).toMatchObject({status: "published", company_internal: true});
    const job = saved.data!.id;
    await form.getByRole("link", {name: "Zurück zum Kurs", exact: true}).click();
    await expect(page).toHaveURL(`/jobs/${job}`);
    await page.goto("/courses");
    await page.getByRole("searchbox", {name: "Suchen", exact: true}).fill(title);
    await expect(card.getByText("Intern ausgeschrieben", {exact: true})).toBeVisible();

    const unassigned = await apiAs(outsider.email);
    expect((await unassigned.rpc("job_detail", {p_job_id: job})).error?.code).toBe("42501");
    const context = await browser.newContext({
        baseURL: process.env.E2E_BASE_URL!, viewport: testInfo.project.use.viewport,
        isMobile: testInfo.project.use.isMobile, hasTouch: testInfo.project.use.hasTouch,
    });
    try {
        const lecturerPage = await context.newPage();
        await login(lecturerPage, teacher.email);
        await lecturerPage.goto(`/jobs/${job}`);
        await expect(lecturerPage.getByText(/Interner Einsatz für eigene Dozierende/)).toBeVisible();
        await expect(lecturerPage.locator(".job-terms-panel .amount")).toHaveCount(0);
        await lecturerPage.getByRole("checkbox", {name: "Konditionen akzeptieren"}).check();
        await lecturerPage.getByRole("button", {name: "Auftrag übernehmen"}).click();
        await expect(lecturerPage.getByRole("status").filter({
            hasText: "Dein Auftrag ist bestätigt. Alle Termine sind reserviert.",
        })).toBeVisible();
        await expect(lecturerPage.locator(".job-terms-panel .amount")).toHaveText(/0,00/);
    } finally {
        await context.close();
    }
});

test("continues from a course template to pricing and saves the linked offer draft", async ({page}) => {
    const operator = await actor("Fictional course offer operator", "admin");
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const templateId = randomUUID(), organisationId = randomUUID();
    const title = `Fictional offer template ${templateId.slice(0, 8)}`;
    const company = `Fictional offer company ${organisationId.slice(0, 8)}`;
    expect((await service.from("organisations").insert({id: organisationId, name: company})).error).toBeNull();
    expect((await service.from("course_templates").insert({id: templateId, title})).error).toBeNull();

    await login(page, operator.email);
    await page.goto("/courses?tab=templates");
    await page.getByRole("searchbox", {name: "Suchen", exact: true}).fill(title);
    const source = page.getByRole("article").filter({
        has: page.getByRole("heading", {name: title, exact: true}),
    });
    await source.getByRole("button", {name: "Aus Vorlage erstellen"}).click();
    const wizard = page.getByRole("dialog", {name: "Kurs- und Auftragsassistent starten"});
    const steps = wizard.getByRole("navigation", {name: "Schritte der Kursplanung"});
    await expect(steps.getByRole("button")).toHaveCount(4);
    for (const name of ["Kursdaten", "Durchführung", "Termine", "Prüfen und speichern"]) {
        await expect(steps.getByRole("button", {name, exact: true})).toBeVisible();
    }
    await a11y(page);
    await expect(wizard.getByLabel("Kursvorlage")).toHaveValue(templateId);
    await wizard.getByLabel("Organisation").selectOption(organisationId);
    await wizard.getByRole("button", {name: "Weiter", exact: true}).click();
    await wizard.getByRole("button", {name: "Weiter", exact: true}).click();
    await expect(steps.getByRole("button", {name: "Termine", exact: true})).toHaveAttribute("aria-current", "step");
    await expect(wizard.getByLabel("Ort / Zugangslink")).toBeHidden();
    const start = DateTime.now().setZone("Europe/Berlin").plus({days: 100}).set({hour: 9, minute: 0});
    await wizard.getByLabel("Beginn 1").fill(start.toFormat("yyyy-MM-dd'T'HH:mm"));
    await wizard.getByLabel("Ende 1").fill(start.plus({hours: 2}).toFormat("yyyy-MM-dd'T'HH:mm"));
    await wizard.getByRole("button", {name: "Termin ergänzen"}).click();
    await wizard.getByRole("button", {name: "Weiter", exact: true}).click();
    await wizard.getByRole("button", {name: "Speichern und Vergütung erfassen"}).click();
    await expect(page).toHaveURL(/\/courses\?offer=[0-9a-f-]+&offerStep=compensation$/);
    const runId = new URL(page.url()).searchParams.get("offer")!;
    const offer = page.getByRole("dialog");
    const pricing = offer.getByRole("group", {name: "Kundenpreis und Dozierendenhonorar"});
    await expect(pricing).toBeVisible();
    await expect(offer.getByRole("button", {name: "Besetzung und Vergütung", exact: true})).toHaveAttribute("aria-current", "step");
    await a11y(page);
    await pricing.getByLabel("Einheit", {exact: true}).selectOption("fixed_total");
    const total = pricing.getByLabel("Voller Auftragspreis gesamt");
    await total.fill("420");
    await offer.getByRole("button", {name: "Weiter", exact: true}).click();
    let release!: () => void;
    const held = new Promise<void>((resolve) => { release = resolve; });
    const endpoint = "**/rest/v1/rpc/training_offer_creator_draft_action";
    await page.route(endpoint, async (route) => {
        if (route.request().postDataJSON()?.p_action === "commit") await held;
        await route.continue();
    });
    try {
        const request = page.waitForRequest((candidate) =>
            candidate.url().endsWith("/training_offer_creator_draft_action")
            && candidate.postDataJSON()?.p_action === "commit",
        );
        await offer.getByRole("button", {name: "Auftragsentwurf speichern", exact: true}).click();
        await request;
        await expect(offer.getByRole("button", {name: "Schließen", exact: true})).toBeDisabled();
        await expect(offer.getByRole("button", {name: "Zurück", exact: true})).toBeDisabled();
        await page.keyboard.press("Escape");
        await expect(offer.getByText("Voller Auftragspreis gesamt · 420,00 €", {exact: true})).toBeVisible();
        release();
        await expect(offer.getByRole("link", {name: "Zurück zum Kurs"})).toBeVisible();
    } finally {
        release();
    }

    const course = await service.from("course_runs").select("organisation_id,template_id")
        .eq("id", runId).single();
    expect(course.error).toBeNull();
    expect(course.data).toMatchObject({organisation_id: organisationId, template_id: templateId});
    const job = await service.from("jobs").select("id,course_run_id,status,job_sessions(course_session_id)")
        .eq("course_run_id", runId).single();
    expect(job.error).toBeNull();
    expect(job.data).toMatchObject({course_run_id: runId, status: "draft"});
    expect(job.data?.job_sessions).toHaveLength(1);
    expect(job.data?.job_sessions[0].course_session_id).toBeTruthy();

    const operatorApi = api(process.env.SUPABASE_ANON_KEY!);
    const session = await operatorApi.auth.signInWithPassword({
        email: operator.email, password: process.env.E2E_PASSWORD!,
    });
    expect(session.error).toBeNull();
    const financialTerms = await operatorApi.rpc("job_lifecycle", {p_job_id: job.data!.id});
    expect(financialTerms.error).toBeNull();
    expect(financialTerms.data).toMatchObject({gross_budget: 420});
});
