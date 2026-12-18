/**
 * Browser workflows for sign-in, profiles, whole-block claims and immediate permission checks.
 * Rendered workflows are checked in isolation; this does not replace manual device/platform acceptance.
 */
import { selectPortalPreference } from "./helpers/preferences";
import {expect, type Page, test} from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import {createClient} from "@supabase/supabase-js";
import {randomUUID} from "node:crypto";
import type {FinanceEarning} from "../../src/features/developer-api/commercial-records-contract";
import {actor, api, assertPasswordOnly, bookableLecturer, checked, signOut} from "./helpers/accounts-support";

const configured = Boolean(
    process.env.SUPABASE_URL &&
    process.env.SUPABASE_SERVICE_ROLE_KEY &&
    process.env.E2E_PASSWORD,
);
test.skip(
    !configured,
    "Real local Supabase fixtures required. Run ./portal start.",
);

/** Creates a local SDK test client with its own nonpersistent Auth session. */
function localClient(key: string) {
    const url = process.env.SUPABASE_URL!;
    if (!["localhost", "127.0.0.1", "[::1]"].includes(new URL(url).hostname))
        throw new Error("E2E mutation fixtures only permit loopback Supabase.");
    return createClient(url, key, {
        auth: {persistSession: false, autoRefreshToken: false},
    });
}

/** Creates the administrative fixture client; its key stays outside the browser application. */
const service = () => localClient(process.env.SUPABASE_SERVICE_ROLE_KEY!);

/** Signs the fictional identity into a real session for API checks outside the browser. */
async function signInApi(email: string) {
    const client = localClient(process.env.SUPABASE_ANON_KEY!);
    const {data, error} = await client.auth.signInWithPassword({
        email,
        password: process.env.E2E_PASSWORD!,
    });
    expect(error, "Real Supabase Auth sign-in succeeds").toBeNull();
    expect(data.user).toBeTruthy();
    return {client, user: data.user!};
}

/** Signs this test actor in through the visible form and waits for confirmed navigation. */
async function login(page: Page, email = process.env.E2E_LECTURER_EMAIL!) {
    await page.goto("/login");
    await page.getByLabel("E-Mail", {exact: true}).fill(email);
    await page
        .getByLabel("Passwort", {exact: true})
        .fill(process.env.E2E_PASSWORD!);
    await page.getByRole("button", {name: "Anmelden", exact: true}).click();
    await expect(page).toHaveURL(/\/$/);
}

/** Checks the rendered state with axe; this does not replace manual accessibility acceptance. */
async function a11y(page: Page) {
    await page.evaluate(() => document.fonts.ready);
    await page.evaluate(async () => {
        // Theme changes animate briefly. Inspect the settled screen, excluding infinite spinners.
        void getComputedStyle(document.documentElement).color;
        await Promise.all(
            document
                .getAnimations()
                .filter(
                    (animation) => animation.effect?.getTiming().iterations !== Infinity,
                )
                .map((animation) => animation.finished.catch(() => undefined)),
        );
    });
    const scan = await new AxeBuilder({page})
        .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
        .analyze();
    const violations = scan.violations.map((violation) => ({
        id: violation.id,
        impact: violation.impact,
        nodes: violation.nodes.map((node) => ({
            target: node.target,
            failure: node.failureSummary,
        })),
    }));
    expect(violations).toEqual([]);
}

test("administration navigation keeps shared workflows together on desktop and mobile", async ({page}, testInfo) => {
    await login(page, process.env.E2E_ADMIN_EMAIL!);
    await page.goto("/admin");
    await expect(page.getByRole("heading", {name: "Verwaltung", exact: true})).toBeVisible();
    const mobile = testInfo.project.name.includes("mobile");
    const more = page.getByLabel("Mehr", {exact: true});
    if (mobile) await more.click();
    const mainMenu = mobile ? page.locator(".mobile-more") : page.locator(".sidebar");
    await expect(mainMenu.getByRole("link", {name: "Verwaltung", exact: true})).toBeVisible();
    await expect(mainMenu.getByRole("link", {name: "Chat", exact: true})).toBeVisible();
    for (const name of ["Verträge", "Leitstand", "Themen & Tools", "Dozierende"])
        await expect(mainMenu.getByRole("link", {name, exact: true})).toHaveCount(0);
    if (mobile) await more.click();
    await page.locator(".account-menu summary").click();
    const accountMenu = page.locator(".account-menu");
    await expect(accountMenu.getByRole("link", {name: "Meine Verträge", exact: true})).toHaveCount(0);
    await accountMenu.getByRole("link", {name: "Mein Profil", exact: true}).click();
    await expect(page).toHaveURL(/\/profile$/);
    const ownContract = page.getByRole("region", {name: "Mein Vertrag", exact: true});
    await ownContract.getByRole("link", {name: "Vertragsverlauf", exact: true}).click();
    await expect(page).toHaveURL(/\/profile\/contracts$/);
    await expect(page.getByRole("heading", {name: "Verträge", exact: true})).toBeVisible();
    await page.goto("/admin");

    const sections = page.getByRole("navigation", {name: "Verwaltung", exact: true});
    const administrationContent = page.locator("main");
    await expect(sections.getByRole("link", {name: /^Plattformfinanzen(?: |$)/})).toBeVisible();
    const files = sections.getByRole("link", {name: /^Dateien(?: |$)/});
    await expect(files).toHaveAttribute("href", "/admin/files");
    await files.click();
    await expect(page).toHaveURL(/\/admin\/files$/);
    await expect(page.getByRole("heading", {name: "Dateien", exact: true})).toBeVisible();
    await expect(page.getByRole("searchbox", {name: "Dateien suchen", exact: true})).toBeVisible();
    await expect(page.getByRole("link", {name: "Kursmaterialien öffnen", exact: true})).toHaveAttribute("href", "/learning?view=materials");
    await sections.getByRole("link", {name: /^Unternehmen & Personen(?: |$)/}).click();
    await expect(page.getByRole("link", {name: /^Unternehmen(?! & Personen)/})).toBeVisible();
    const staffContracts = administrationContent.getByRole("link", {name: /^Verträge(?: |$)/});
    await expect(staffContracts).toHaveAttribute("href", "/admin/contracts");
    await staffContracts.click();
    await expect(page).toHaveURL(/\/admin\/contracts$/);
    await expect(page.getByRole("button", {name: "Ausgeführten Vertrag hinterlegen", exact: true})).toBeVisible();
    const activeSection = sections.getByRole("link", {name: /^Unternehmen & Personen(?: |$)/});
    await expect(activeSection).toHaveAttribute("aria-current", "location");
    const sectionDescription = sections.getByText("Alle verfügbaren Verwaltungsaufgaben auf einen Blick.", {exact: true});
    if (mobile) {
        // Every area remains reachable while the title and task stay near the top.
        await expect(sectionDescription).toBeHidden();
        await expect(sections.getByRole("link")).toHaveCount(6);
        expect(await sections.evaluate((nav) => nav.getBoundingClientRect().height)).toBeLessThan(160);
        expect(await sections.getByRole("link").evaluateAll((links) =>
            links.every((link) => link.getBoundingClientRect().height >= 44),
        )).toBe(true);
        await activeSection.focus();
        await expect(activeSection).toBeFocused();
    } else {
        await expect(sectionDescription).toBeVisible();
    }
    await sections.getByRole("link", {name: /^Unternehmen & Personen(?: |$)/}).click();
    await page.getByRole("link", {name: /^Dozierende(?: |$)/}).click();
    await expect(page).toHaveURL(/\/people$/);
    await expect(page.getByRole("heading", {name: "Dozierende", exact: true})).toBeVisible();
    await expect(sections.getByRole("link", {name: /^Unternehmen & Personen(?: |$)/})).toHaveAttribute("aria-current", "location");

    await sections.getByRole("link", {name: /^Kursbetrieb(?: |$)/}).click();
    await expect(page.getByRole("link", {name: /^Themen & Tools(?: |$)/})).toHaveAttribute("href", "/topics");
    await expect(administrationContent.getByRole("link", {name: /^Verträge(?: |$)/})).toHaveCount(0);
    const courseOperations = page.getByRole("navigation", {name: "Kursbetrieb", exact: true});
    await expect(courseOperations.getByRole("link", {name: /^Kursanfragen/})).toHaveAttribute("href", "/enquiries");
    await expect(courseOperations.getByRole("link", {name: /^Kursabschluss-Nachbereitung/})).toHaveAttribute("href", "/workbench");
    await courseOperations.getByRole("link", {name: /^Kurse & Aufträge/}).click();
    await expect(page.getByRole("heading", {name: "Kurse & Aufträge verwalten", exact: true})).toBeVisible();
    await expect(page.getByRole("link", {name: "Einsprüche prüfen", exact: true})).toHaveAttribute("href", "/admin/assignments?view=appeals");
    await expect(page.getByRole("link", {name: "Aufträge verwalten", exact: true})).toHaveAttribute("href", "/admin/assignments?view=jobs");
    await expect(page.getByRole("link", {name: "Eigenständigen Auftrag anlegen", exact: true})).toHaveAttribute("href", "/admin/assignments?create=job");
    await page.getByRole("link", {name: "Unterrichtsblöcke importieren", exact: true}).click();
    await expect(page).toHaveURL(/\/admin\/assignments\?view=training-import$/);
    await expect(page.getByRole("button", {name: "JSON-Vorlage herunterladen", exact: true})).toBeVisible();
    await sections.getByRole("link", {name: /^Plattformbetrieb(?: |$)/}).click();
    await expect(page.getByRole("link", {name: /^Leitstand(?: |$)/})).toHaveAttribute("href", "/control-center");
    await expect(page.getByRole("link", {name: /^Unternehmenssichtbarkeit/})).toHaveAttribute("href", "/admin/assignment-customer");
    const danger = page.getByRole("region", {name: "Danger Zone"});
    await expect(danger).toContainClass("admin-danger-zone");
    await expect(danger.getByRole("link", {name: /^Löschverwaltung/})).toHaveAttribute("href", "/admin/deletions");
    await page.getByRole("link", {name: /^Leitstand(?: |$)/}).click();
    const confirmedFinances = page.getByRole("region", {name: "Finanzen bestätigter Aufträge", exact: true});
    await expect(confirmedFinances.getByRole("columnheader", {name: "Vereinbarte Dozentenkosten"})).toBeVisible();
    await expect(confirmedFinances.getByRole("spinbutton")).toHaveCount(0);
    await page.getByText("Zeitraum ändern", {exact: true}).click();
    const dates = page.locator(".finance-period");
    const until = dates.locator('input[type="date"]').last();
    const show = dates.getByRole("button", {name: "Zeitraum anzeigen", exact: true});
    await expect(show).toBeVisible();
    if (!mobile) {
        const fieldBox = (await until.boundingBox())!;
        const buttonBox = (await show.boundingBox())!;
        expect(Math.abs(fieldBox.y + fieldBox.height - buttonBox.y - buttonBox.height)).toBeLessThan(2);
    }
    await show.click();
    await show.press("Escape");
    await sections.getByRole("link", {name: /^Kursbetrieb(?: |$)/}).click();
    await page.getByRole("link", {name: /^Auftragsänderungen(?: |$)/}).click();
    await expect(page).toHaveURL(/\/changes$/);
    await expect(page.getByRole("heading", {name: "Änderungsanträge", exact: true})).toBeVisible();
});

test("section controls remain usable and file search clears its icon on desktop and mobile", async ({page}, testInfo) => {
    await login(page, process.env.E2E_ADMIN_EMAIL!);
    await page.goto("/chats");
    const forum = page.getByRole("link", {name: /^Forum(?: |$)/});
    await expect(forum).toBeVisible();
    await expect(forum).toHaveAccessibleName(/Stelle Fragen und tausche Erfahrungen/i);
    await forum.click();
    await expect(forum).toHaveAttribute("aria-current", "page");
    await expect(page.getByRole("searchbox", {name: "Forum durchsuchen"})).toBeVisible();
    await expect(page.getByRole("navigation", {name: "Forum-Inhalte"})).toHaveCount(0);

    await page.goto("/courses");
    const courseSections = page.getByRole("navigation", {name: "Kursbereiche"});
    await expect(courseSections.getByText("Kursbereitschaft", {exact: true})).toBeVisible();
    await expect(courseSections.getByText("Klassenbuch", {exact: true})).toHaveCount(0);
    await page.goto("/lms");
    const lmsSections = page.getByRole("navigation", {name: "LMS-Bereiche", exact: true});
    const classLog = {name: "Klassenbuch", exact: true};
    if (testInfo.project.use.isMobile) {
        const section = lmsSections.getByRole("combobox", {name: "LMS-Bereich", exact: true});
        await expect(section).toHaveValue("courses");
        await expect(section.getByRole("option", classLog)).toHaveCount(0);
        await page.goto("/lms?view=classLog");
        await expect(section).toHaveValue("classLog");
    } else {
        await expect(lmsSections.getByRole("link", {name: "Kurse", exact: true})).toHaveAttribute("aria-current", "page");
        await expect(lmsSections.getByRole("link", classLog)).toHaveCount(0);
        await page.goto("/lms?view=classLog");
        await expect(lmsSections.getByRole("link", classLog)).toHaveAttribute("aria-current", "page");
    }
    await expect(page.getByRole("group", classLog)).toBeVisible();

    await page.goto("/assistance");
    const helpSections = page.getByRole("navigation", {name: "Hilfe & Support", exact: true});
    await expect(helpSections.getByRole("link", {name: "Meine Tickets"})).toBeVisible();
    await expect(page.getByRole("button", {name: "Probleme lösen", exact: true})).toBeVisible();
    await expect(page.getByRole("link", {name: /^Swagger UI|^OpenAPI JSON/})).toHaveCount(0);
    await helpSections.getByRole("link", {name: "API & Integrationen"}).click();
    await expect(helpSections.getByRole("link", {name: "API & Integrationen"})).toHaveAttribute("aria-current", "page");
    await page.getByRole("link", {name: /^API-Dokumentation(?: |$)/}).click();
    await expect(page.getByRole("heading", {name: "API-Dokumentation", exact: true})).toBeVisible();
    await page.getByRole("link", {name: "Swagger UI", exact: true}).click();
    await expect(page.getByRole("heading", {name: "Swagger UI", exact: true})).toBeVisible();

    await page.goto("/files");
    const search = page.getByRole("searchbox", {name: "Dateien suchen"});
    await expect(search).toBeVisible();
    expect(await search.evaluate((input) => {
        const base = input.getBoundingClientRect();
        const icon = input.parentElement!.querySelector("svg")!.getBoundingClientRect();
        return base.left + Number.parseFloat(getComputedStyle(input).paddingLeft) > icon.right;
    })).toBe(true);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
        await page.evaluate(() => document.documentElement.clientWidth + 1),
    );
});

test("staff analytics filters and forecast charts work across viewport sizes", async ({page}) => {
    const worksheetLecturer = await bookableLecturer("Fictional forecast lecturer");
    const fixture = randomUUID();
    const starts = Date.now() + 7 * 86_400_000;
    await checked(service().from("jobs").insert({
        id: fixture,
        title: `Fictional confirmed forecast ${fixture.slice(0, 8)}`,
        description: "Fictional analytics fixture.",
        customer_name: "Fictional customer",
        delivery_type: "online",
        location: "Online",
        time_zone: "Europe/Berlin",
        status: "published",
        amount: 125,
        currency: "EUR",
        rate_unit: "fixed_total",
        total_amount: 125,
        terms: "Fictional lecturer terms.",
        requires_contract: false,
    }));
    await checked(service().from("job_sessions").insert({
        job_id: fixture,
        starts_at: new Date(starts).toISOString(),
        ends_at: new Date(starts + 3_600_000).toISOString(),
    }));
    const lecturerApi = await signInApi(worksheetLecturer.email);
    expect(await checked(lecturerApi.client.rpc("claim_job", {
        p_job_id: fixture,
        p_idempotency_key: randomUUID(),
        p_terms_version: 1,
    }))).toMatchObject({status: "confirmed"});

    await login(page, process.env.E2E_ADMIN_EMAIL!);
    await page.goto("/admin/finance/analytics");
    await expect(page.getByRole("heading", {name: "Analysen", exact: true})).toBeVisible();
    const financeNav = page.getByRole("main").getByRole("navigation", {name: "Plattformfinanzen", exact: true});
    const general = financeNav.getByRole("link", {name: "Analysen", exact: true});
    const learning = financeNav.getByRole("link", {name: "LMS-Analysen", exact: true});
    await expect(page.getByRole("link", {name: "LMS-Analysen", exact: true})).toHaveCount(1);
    await expect(general).toHaveAttribute("aria-current", "page");
    await learning.press("Enter");
    await expect(page.getByRole("heading", {name: "LMS-Analysen", exact: true})).toBeVisible();
    await expect(learning).toHaveAttribute("aria-current", "page");
    await expect(general).not.toHaveAttribute("aria-current");
    await general.click();
    await expect(page.getByRole("heading", {name: "Analysen", exact: true})).toBeVisible();
    await expect(general).toHaveAttribute("aria-current", "page");
    const reportOptions = page.locator("summary").filter({hasText: "Auswertung filtern"});
    await expect(page.getByLabel("Zeitraum", {exact: true})).toBeHidden();
    await reportOptions.focus();
    await expect(reportOptions).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.getByLabel("Zeitraum", {exact: true})).toBeVisible();
    await page.getByLabel("Zeitraum", {exact: true}).selectOption("previousQuarter");
    await reportOptions.press("Enter");
    const timeline = page.locator("section").filter({has: page.getByRole("heading", {name: "Bestätigte Aufträge", exact: true})});
    await timeline.getByLabel("Zeige im Auftragsdiagramm").selectOption("past");
    await expect(timeline.locator(".analytics-key").getByText("Vergangen", {exact: true})).toBeVisible();
    await expect(timeline.locator(".analytics-key").getByText("Bevorstehend", {exact: true})).toHaveCount(0);
    const financial = page.locator("section").filter({has: page.getByRole("heading", {name: "Finanzverlauf", exact: true})});
    await financial.getByLabel("Darstellung").selectOption("cumulative");
    await expect(financial.getByText("Kumulierte Werte als Tabelle")).toBeVisible();
    const forecast = page.locator("section").filter({has: page.getByRole("heading", {name: "Vorschau bestätigter Aufträge", exact: true})});
    const forecastOptions = forecast.locator("summary").filter({hasText: "Zeitraum und Währung"});
    await forecastOptions.press("Enter");
    await forecast.getByLabel("Vorschauzeitraum").selectOption("30");
    await forecastOptions.press("Enter");
    await expect(forecast.getByLabel("Annahmewahrscheinlichkeit")).toHaveCount(0);
    await expect(forecast.locator(".analytics-bar[title*='Bestätigte Dozentenkosten']").first()).toBeVisible();
    await forecast.getByText("Monatswerte als Tabelle", {exact: true}).click();
    await expect(forecast.getByRole("columnheader", {name: "Bestätigter bekannter Umsatz"})).toBeVisible();
    await expect(forecast.getByRole("columnheader", {name: "Bestätigte Dozentenkosten"})).toBeVisible();
    await expect(page.getByRole("heading", {name: "Erfasste Zahlungen im Monatsverlauf"})).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
        await page.evaluate(() => document.documentElement.clientWidth + 1),
    );
    await reportOptions.press("Enter");
    await page.getByRole("button", {name: "Filter zurücksetzen", exact: true}).click();
    await expect(page.getByLabel("Zeitraum", {exact: true})).toHaveValue("around");
    await page.goto("/admin/finance");
    const compact = page.locator(".finance-forecast-overview");
    await expect(compact.getByRole("heading", {name: "Vorschau bestätigter Aufträge", exact: true})).toBeVisible();
    await expect(compact.getByText("Bestätigter bekannter Umsatz", {exact: true})).toBeVisible();
    await expect(compact.getByLabel("Vorschauzeitraum")).toBeHidden();
    const options = compact.locator("summary").filter({hasText: "Zeitraum und Währung"});
    await options.press("Enter");
    const forecastChange = page.waitForRequest((request) => {
        if (!new URL(request.url()).pathname.endsWith("/rpc/finance_forecast")) return false;
        const body = request.postDataJSON();
        return body?.p_pipeline_probability === 0 && Date.parse(body.p_until) - Date.parse(body.p_from) === 60 * 86_400_000;
    });
    await compact.getByLabel("Vorschauzeitraum").selectOption("60");
    await forecastChange;
    await expect(compact.locator(".result-filter-context")).toHaveText(/Nächste 60 Tage/);
    await expect(compact.getByLabel("Annahmewahrscheinlichkeit")).toHaveCount(0);
    await options.press("Enter");
    await expect(compact.getByLabel("Vorschauzeitraum")).toBeHidden();
    const sections = page.getByRole("main").getByRole("navigation", {name: "Plattformfinanzen", exact: true});
    await expect(sections.getByRole("link", {name: "Analysen", exact: true})).toHaveAttribute("href", "/admin/finance/analytics");
});

test("dual-role finance keeps personal and platform reports separate", async ({page}) => {
    const manager = await actor("Fictional finance lecturer", "management");
    const control = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    try {
        await checked(control.from("user_roles").insert({user_id: manager.id, role: "lecturer"}));
        await login(page, manager.email);
        await page.goto("/");
        const shortcuts = page.getByRole("navigation", {name: "Direkt weiter", exact: true});
        await expect(shortcuts).toBeVisible();
        await expect(page.locator(".dashboard-metrics + nav").and(shortcuts)).toBeVisible();
        await page.goto("/finance");
        await expect(page.getByRole("navigation", {name: "Meine Finanzen", exact: true}).getByRole("link", {name: /^Analysen(?: |$)/}))
            .toHaveAttribute("href", "/finance/analytics");
        await expect(page.getByRole("heading", {name: "Meine Finanzen", exact: true})).toBeVisible();
        await expect(page.getByRole("checkbox", {name: "Alle Dozierenden anzeigen", exact: true})).toHaveCount(0);
        const personalReport = page.waitForRequest((request) =>
            new URL(request.url()).pathname.endsWith("/rpc/analytics_report"),
        );
        await page.getByRole("navigation", {name: "Meine Finanzen", exact: true})
            .getByRole("link", {name: /^Analysen(?: |$)/}).click();
        expect((await personalReport).postDataJSON()).toMatchObject({p_scope: "personal"});
        const scopes = page.getByRole("navigation", {name: "Finanzbereich", exact: true});
        await expect(scopes.getByRole("link", {name: "Eigene Honorare", exact: true})).toHaveAttribute("aria-current", "page");
        await scopes.getByRole("link", {name: "Plattformfinanzen", exact: true}).click();
        await expect(page).toHaveURL(/\/admin\/finance$/);
        await expect(page.getByRole("heading", {name: "Plattformfinanzen", exact: true})).toBeVisible();
        await expect(scopes.getByRole("link", {name: "Plattformfinanzen", exact: true})).toHaveAttribute("aria-current", "page");
        const finance = page.getByRole("main").getByRole("navigation", {name: "Plattformfinanzen", exact: true});
        const staffReport = page.waitForRequest((request) =>
            new URL(request.url()).pathname.endsWith("/rpc/analytics_report"),
        );
        await finance.getByRole("link", {name: /^Analysen(?: |$)/}).click();
        expect((await staffReport).postDataJSON()).toMatchObject({p_scope: "staff"});
        await expect(page.getByLabel("Ansicht", {exact: true})).toHaveCount(0);
        await finance.getByRole("link", {name: "Exporte", exact: true}).click();
        await expect(page).toHaveURL(/\/admin\/finance\/exports$/);
        await expect(page.getByRole("heading", {level: 1, name: "Exporte", exact: true})).toBeVisible();
        const source = page.getByLabel("Rechnungsquelle", {exact: true});
        await expect(source).toHaveValue("lecturer_all");
        await expect(source.locator('option[value="own"]')).toHaveCount(0);
        await scopes.getByRole("link", {name: "Eigene Honorare", exact: true}).click();
        await expect(page).toHaveURL(/\/finance$/);
        await expect(page.getByRole("heading", {name: "Meine Finanzen", exact: true})).toBeVisible();
        const personalFinance = page.getByRole("main").getByRole("navigation", {name: "Meine Finanzen", exact: true});
        await personalFinance.getByRole("link", {name: "Exporte", exact: true}).click();
        await expect(page).toHaveURL(/\/finance\/exports$/);
        await expect(page.getByRole("heading", {level: 1, name: "Exporte", exact: true})).toBeVisible();
        await expect(source).toHaveCount(0);
    } finally {
        await checked(control.auth.admin.deleteUser(manager.id));
    }
});

test("finance earnings render the next batch when their own list is scrolled", async ({page}) => {
    const lecturer = await bookableLecturer("Fictional finance paging lecturer");
    await login(page, lecturer.email);
    const earnings: FinanceEarning[] = Array.from({length: 25}, (_, index) => ({
        claim_id: randomUUID(),
        job_id: randomUUID(),
        lecturer_id: lecturer.id,
        lecturer_name: lecturer.name,
        title: `Fictional paged earnings ${index + 1}`,
        customer_name: "Fictional finance academy",
        starts_at: "2057-05-06T08:00:00Z",
        ends_at: "2057-05-06T09:00:00Z",
        amount: 120,
        rate_unit: "fixed_total",
        total_amount: 120,
        currency: "EUR",
        stage: "expected",
        invoice_id: null,
        invoice_eligible_at: "2057-05-06T09:00:00Z",
        invoice_review_required: false,
        invoice_review_reason: null,
        invoice_review_status: null,
        invoice_review_note: null,
    }));
    const snapshotPath = "**/rest/v1/rpc/finance_earnings_snapshot";
    await page.route(snapshotPath, route => route.fulfill({json: earnings}));
    const read = page.waitForRequest(snapshotPath);
    await page.goto("/finance");
    const request = await read;
    expect(request.method()).toBe("POST");
    expect(request.postDataJSON()).toEqual({p_all: false});
    const region = page.getByRole("region", {name: "Vereinbarte Honorare", exact: true});
    await expect(region.getByRole("row")).toHaveCount(13);
    await region.scrollIntoViewIfNeeded();
    await region.evaluate(el => el.scrollTop = el.scrollHeight);
    await expect(region.getByRole("row")).toHaveCount(25);
    await region.evaluate(el => el.scrollTop = el.scrollHeight);
    await expect(region.getByRole("row")).toHaveCount(26);
    await expect(region.getByText("Fictional paged earnings 25", {exact: true})).toBeVisible();
});

test("private routes require real authentication and login is accessible", async ({
                                                                                      page,
                                                                                  }, testInfo) => {
    await page.goto("/jobs");
    await expect(page).toHaveURL(/\/login/);
    await expect(
        page.getByRole("button", {name: "Anmelden", exact: true}),
    ).toBeVisible();
    await a11y(page);
    await page.screenshot({
        path: `.local/screenshots/${testInfo.project.name}-login.png`,
        fullPage: true,
    });
});

test("lecturer signs in, edits bilingual profile and persists it on reload", async ({
                                                                                        page,
                                                                                    }, testInfo) => {
    await login(page);
    await expect(
        page.getByRole("region", {name: "Arbeitsbereich"}),
    ).toBeVisible();
    await page.screenshot({
        path: `.local/screenshots/${testInfo.project.name}-dashboard.png`,
        fullPage: true,
    });
    await page.goto("/profile");
    const text = `Lokale QA ${testInfo.project.name}`;
    const english = `Local QA ${testInfo.project.name}`;
    const form = page.locator("form.profile-form").filter({has: page.locator("#bio-de")});
    await form.getByLabel("Über mich (Deutsch)", {exact: true}).fill(text);
    await form.getByLabel("Über mich (Englisch)", {exact: true}).fill(english);
    await form
        .getByRole("button", {name: "Profil speichern", exact: true})
        .click();
    await expect(form.getByRole("status")).toContainText(/gespeichert/i);
    await page.reload();
    await expect(form.getByLabel("Über mich (Deutsch)", {exact: true})).toHaveValue(text);
    await expect(form.getByLabel("Über mich (Englisch)", {exact: true})).toHaveValue(english);
    await a11y(page);
});

test("opens the current teaching agreement from the profile and retains earlier versions in the history", async ({page}) => {
    const lecturer = await actor("Fictional profile contract lecturer", "lecturer");
    const control = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const earlier = "Fictional earlier version";
    const latest = "Fictional current version";
    const expired = "Fictional newer expired version";
    await checked(control.from("contracts").insert([
        {user_id: lecturer.id, title: earlier, version: 1, status: "expired", effective_from: "2025-01-01T00:00:00Z"},
        {user_id: lecturer.id, title: latest, version: 2, status: "active", effective_from: "2026-01-01T00:00:00Z"},
        {user_id: lecturer.id, title: expired, version: 3, status: "expired", effective_from: "2026-03-01T00:00:00Z"},
    ]));
    await login(page, lecturer.email);
    await page.locator(".account-menu summary").click();
    const account = page.locator(".account-menu");
    await expect(account.locator('a[href="/profile/contracts"]')).toHaveCount(0);
    await account.getByRole("link", {name: "Mein Profil", exact: true}).click();
    const contract = page.getByRole("region", {name: "Mein Vertrag", exact: true});
    await expect(contract.getByRole("heading", {name: latest, exact: true})).toBeVisible();
    await expect(contract.getByText(earlier, {exact: true})).toHaveCount(0);
    await expect(contract.getByText(expired, {exact: true})).toHaveCount(0);
    const files = contract.locator("summary").filter({hasText: "Eigene Vertragsdateien"});
    await files.press("Enter");
    await expect(contract.getByText("Eigenen Vertrag hochladen", {exact: true})).toBeVisible();
    await contract.getByRole("link", {name: "Vertragsverlauf", exact: true}).click();
    await expect(page.getByRole("heading", {name: earlier, exact: true})).toBeVisible();
    await expect(page.getByRole("heading", {name: latest, exact: true})).toBeVisible();
    await expect(page.getByRole("heading", {name: expired, exact: true})).toBeVisible();
});

test("combined filters find a real job, claim confirms all five sessions and immutable fee", async ({
                                                                                                        page,
                                                                                                    }, testInfo) => {
    const id = randomUUID();
    const title = `QA Python ${testInfo.project.name} ${id.slice(0, 8)}`;
    const starts = new Date();
    starts.setUTCDate(
        starts.getUTCDate() +
        15 +
        (testInfo.project.name.includes("mobile") ? 8 : 0),
    );
    starts.setUTCHours(8, 0, 0, 0);
    const {data: accounts} = await service().auth.admin.listUsers({
        perPage: 1000,
    });
    const lecturer = accounts!.users.find(
        (user) => user.email === process.env.E2E_LECTURER_EMAIL,
    )!;
    const {data: previous} = await service()
        .from("assignment_sessions")
        .select("ends_at")
        .eq("lecturer_id", lecturer.id)
        .lt("ends_at", "2030-01-01T00:00:00Z")
        .order("ends_at", {ascending: false})
        .limit(1);
    if (previous?.[0] && new Date(previous[0].ends_at) >= starts) {
        starts.setTime(new Date(previous[0].ends_at).getTime() + 2 * 86_400_000);
        starts.setUTCHours(8, 0, 0, 0);
    }
    const {error: jobError} = await service().from("jobs").insert({
        id,
        title,
        description: "Fiktiver Testauftrag mit fünf Terminen.",
        customer_name: "QA Beispiel Akademie",
        delivery_type: "online",
        location: "Online",
        time_zone: "Europe/Berlin",
        status: "published",
        amount: 400,
        currency: "EUR",
        rate_unit: "per_day",
        total_amount: 2000,
        terms: "Fiktive Testkonditionen Version 1.",
        terms_version: 1,
        requires_contract: true,
    });
    expect(jobError).toBeNull();
    const sessions = Array.from({length: 5}, (_, index) => {
        const start = new Date(starts);
        start.setUTCDate(start.getUTCDate() + index);
        return {
            job_id: id,
            starts_at: start.toISOString(),
            ends_at: new Date(start.getTime() + 6 * 3600_000).toISOString(),
        };
    });
    const {error: sessionError} = await service()
        .from("job_sessions")
        .insert(sessions);
    expect(sessionError).toBeNull();
    await login(page);
    await page.goto("/jobs");
    await page.getByText("Filter & Ansichten", {exact: true}).click();
    await page
        .getByRole("searchbox", {name: "Suchtext", exact: true})
        .fill(title);
    await page.getByLabel("Durchführung", {exact: true}).selectOption("online");
    await page.getByLabel("Währung", {exact: true}).selectOption("EUR");
    await page.getByLabel("Gesamthonorar ab", {exact: true}).fill("1900");
    await page
        .getByRole("button", {name: "Filter anwenden", exact: true})
        .click();
    const result = page.getByRole("link", {name: new RegExp(title)}).first();
    await expect(result).toBeVisible();
    if (testInfo.project.name === "mobile-chromium") {
        const panel = await page.locator(".result-filter-panel").boundingBox();
        const link = await result.boundingBox();
        expect(link!.y).toBeGreaterThanOrEqual(panel!.y + panel!.height);
    }
    await result.click();
    await expect(page).toHaveURL(new RegExp(`/jobs/${id}`));
    await expect(page.getByText(/2\.000,00\s*€/).first()).toBeVisible();
    await page.getByLabel(/Konditionen akzeptieren/).check();
    await page
        .getByRole("button", {name: "Auftrag übernehmen", exact: true})
        .click();
    // Wait for the actual claim receipt while the page may refresh related panels.
    await expect(page.getByRole("status").filter({
        hasText: /^Dein Auftrag ist bestätigt\. Alle Termine sind reserviert\.$/,
    })).toBeVisible();
    const {client, user} = await signInApi(process.env.E2E_LECTURER_EMAIL!);
    const {data: claims, error} = await client
        .from("job_claims")
        .select("*")
        .eq("job_id", id);
    expect(error).toBeNull();
    expect(claims).toHaveLength(1);
    const claim = claims![0];
    expect(claim).toMatchObject({
        lecturer_id: user.id,
        status: "confirmed",
        amount: 400,
        total_amount: 2000,
        currency: "EUR",
        terms_version: 1,
        terms: "Fiktive Testkonditionen Version 1.",
    });
    const {data: allocations, error: allocationError} = await client
        .from("assignment_sessions")
        .select("starts_at,ends_at,released_at")
        .eq("claim_id", claim.id)
        .order("starts_at");
    expect(allocationError).toBeNull();
    expect(allocations?.map((entry) => ({
        starts_at: new Date(entry.starts_at).toISOString(),
        ends_at: new Date(entry.ends_at).toISOString(),
        released_at: entry.released_at,
    }))).toEqual(sessions.map(({starts_at, ends_at}) => ({starts_at, ends_at, released_at: null})));
    // Raw job rows are hidden from lecturers after claiming until the company
    // identity reveal window. The authorized detail projection still exposes
    // lifecycle status without revealing protected columns.
    const {data: storedJob, error: storedJobError} = await client.rpc("job_detail", {
        p_job_id: id,
    });
    expect(storedJobError).toBeNull();
    expect((storedJob as {status?: string} | null)?.status).toBe("filled");

    // From the confirmed job the action opens this exact assignment's draft.
    await page.locator(".changes-linked").getByRole("link", {
        name: "Änderungsantrag erstellen", exact: true,
    }).click();
    const amendment = page.getByRole("dialog", {name: "Änderungsantrag erstellen"});
    await expect(amendment.getByLabel("Bestätigter Auftrag", {exact: true})).toHaveValue(claim.id);
    await page.keyboard.press("Escape");
    await expect(amendment).not.toBeVisible();

    await page.goto("/calendar");
    await expect(
        page.getByRole("heading", {name: /Kalender/}).first(),
    ).toBeVisible();
    await page.screenshot({
        path: `.local/screenshots/${testInfo.project.name}-calendar.png`,
        fullPage: true,
    });
});

test("private calendar event is persisted and invisible to another lecturer", async ({
                                                                                         page,
                                                                                     }, testInfo) => {
    const title = `Privat QA ${randomUUID().slice(0, 8)}`;
    await login(page);
    await page.goto("/calendar");
    await page
        .getByRole("button", {name: "Privaten Termin hinzufügen", exact: true})
        .click();
    await page.getByLabel("Titel", {exact: true}).fill(title);
    await page.getByLabel("Beginn", {exact: true}).fill("2030-05-06T10:00");
    await page.getByLabel("Ende", {exact: true}).fill("2030-05-06T11:00");
    await page
        .getByRole("button", {name: "Termin speichern", exact: true})
        .click();
    await expect(page.getByRole("status")).toContainText(/gespeichert/i);
    const owner = await signInApi(process.env.E2E_LECTURER_EMAIL!);
    const other = await signInApi(process.env.E2E_OTHER_EMAIL!);
    const {data: own, error} = await owner.client
        .from("personal_events")
        .select("*")
        .eq("title", title);
    expect(error).toBeNull();
    expect(own).toHaveLength(1);
    const {data: stolen, error: stolenError} = await other.client
        .from("personal_events")
        .select("*")
        .eq("id", own![0].id);
    expect(stolenError).toBeNull();
    expect(stolen).toEqual([]);
    const {data: mutated, error: mutationError} = await other.client
        .from("personal_events")
        .update({title: "forged"})
        .eq("id", own![0].id)
        .select();
    expect(mutationError).toBeNull();
    expect(mutated).toEqual([]);
    await a11y(page);
    const overflow = await page.evaluate(
        () => document.documentElement.scrollWidth > window.innerWidth,
    );
    expect(overflow, `${testInfo.project.name} has no horizontal overflow`).toBe(
        false,
    );
});

test("role changes and private profile reads fail through the real REST API", async () => {
    const {client, user} = await signInApi(process.env.E2E_LECTURER_EMAIL!);
    const other = await signInApi(process.env.E2E_OTHER_EMAIL!);
    const {error: escalationError} = await client
        .from("user_roles")
        .insert({user_id: user.id, role: "admin"});
    expect(escalationError, "Lecturer cannot grant own admin role").toBeTruthy();
    const {data: profile, error: profileError} = await client
        .from("profiles")
        .select("*")
        .eq("id", other.user.id);
    expect(profileError).toBeNull();
    expect(profile).toEqual([]);
});

test("language changes preserve input, themes render accessibly, offline mutations stay disabled", async ({
                                                                                                              page,
                                                                                                              context,
                                                                                                          }, testInfo) => {
    await page.emulateMedia({reducedMotion: "reduce"});
    // This journey persists language and theme. Keep those writes off the shared lecturer.
    const lecturer = await actor("Fictional language and theme lecturer", "lecturer");
    await login(page, lecturer.email);
    await page.goto("/profile");
    // The shortcut moves keyboard focus to the existing personal-data form.
    const editProfile = page.getByRole("button", {name: "Profil bearbeiten", exact: true});
    await editProfile.focus();
    await page.keyboard.press("Enter");
    const formHeading = page.getByRole("heading", {name: "Mein Profil", level: 2, exact: true});
    await expect(formHeading).toBeFocused();
    await expect(formHeading).toBeInViewport();
    await page.keyboard.press("Tab");
    await expect(page.getByLabel("Anzeigename", {exact: true})).toBeFocused();
    const draft = `Ungespeicherter Sprachtest ${randomUUID().slice(0, 8)}`;
    await page.getByLabel("Über mich (Deutsch)", {exact: true}).fill(draft);
    await selectPortalPreference(page, "language", "en");
    await expect(page.getByRole("button", {name: "Edit profile", exact: true})).toBeVisible();
    await expect(page.getByLabel("About me (German)", {exact: true})).toHaveValue(draft);
    await selectPortalPreference(page, "theme", "dark");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    await a11y(page);
    await page.screenshot({
        path: `.local/screenshots/${testInfo.project.name}-profile-dark-en.png`,
        fullPage: true,
    });
    await selectPortalPreference(page, "theme", "light");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    await a11y(page);
    await page.emulateMedia({colorScheme: "dark"});
    await selectPortalPreference(page, "theme", "system");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    await context.setOffline(true);
    await expect(page.getByRole("status").filter({hasText: /You are offline/})).toBeVisible();
    await expect(
        page.getByRole("button", {name: "Save profile", exact: true}),
    ).toBeDisabled();
    await context.setOffline(false);
    await expect(
        page.getByRole("button", {name: "Save profile", exact: true}),
    ).toBeEnabled();
});

/** Uses the real password-only session before exercising database-authorized admin forms. */
async function adminSession(page: Page) {
    const {client} = await signInApi(process.env.E2E_ADMIN_EMAIL!);
    await assertPasswordOnly(client);
    await login(page, process.env.E2E_ADMIN_EMAIL!);
}

test("admin uses password-only access and publishes a five-session job through the UI", async ({
                                                                                                   page,
                                                                                               }, testInfo) => {
    test.setTimeout(70_000);
    await adminSession(page);
    await page.goto("/admin?create=job");
    const title = `QA Verwaltung ${testInfo.project.name} ${randomUUID().slice(0, 8)}`;
    await page.getByLabel("Titel der Stellenanzeige", {exact: true}).fill(title);
    await page
        .getByLabel("Beschreibung", {exact: true})
        .fill("Fiktiver über die echte Adminoberfläche angelegter Testauftrag.");
    await page.getByLabel("Unternehmen", {exact: true}).fill("QA Beispielunternehmen");
    await page
        .getByLabel("Konditionen", {exact: true})
        .fill("Fiktive lokale QA-Konditionen.");
    // A standalone offer starts with five date rows. Replace the suggested
    // dates in those rows, including a different interval on the second day.
    const schedule = page.getByRole("region", {name: "Termine", exact: true});
    const year = new Date().getUTCFullYear() + 1;
    const days = [12, 13, 14, 15, 16];
    await expect(schedule.getByLabel(/^Beginn \d+$/)).toHaveCount(days.length);
    for (const [index, day] of days.entries()) {
        const start = index === 1 ? "10:30" : "09:00";
        const end = index === 1 ? "16:00" : "17:00";
        await schedule.getByLabel(`Beginn ${index + 1}`, {exact: true}).fill(`${year}-06-${day}T${start}`);
        await schedule.getByLabel(`Ende ${index + 1}`, {exact: true}).fill(`${year}-06-${day}T${end}`);
    }
    await page.getByRole("button", {name: "Weiter", exact: true}).click();
    await page.getByLabel("Einheit", {exact: true}).selectOption("per_day");
    await page
        .getByLabel("Voller Auftragspreis je Einheit", {exact: true})
        .fill("450");
    await page.getByLabel("Währung", {exact: true}).selectOption("EUR");
    await expect(page.getByLabel("Voller Auftragspreis gesamt", {exact: true})).toHaveCount(0);
    await expect(page.getByText(
        "Berechneter Gesamtbetrag 2.250,00 € · 5 Unterrichtstage × 450,00 €",
        {exact: true},
    )).toBeVisible();
    await page.getByRole("button", {name: "Weiter", exact: true}).click();
    await expect(page.getByRole("heading", {name: "Prüfen und speichern"})).toBeVisible();
    const [savedDraft] = await Promise.all([
        page.waitForResponse(
            (response) =>
                response.request().method() === "POST" &&
                new URL(response.url()).pathname.endsWith("/rest/v1/rpc/training_offer_creator_draft_action") &&
                response.request().postDataJSON()?.p_action === "commit",
            {timeout: 25_000},
        ),
        page.getByRole("button", {name: "Veröffentlichung prüfen", exact: true}).click(),
    ]);
    expect(savedDraft.ok(), "The server confirms the private draft").toBe(true);
    const {job_id: publishedId} = await savedDraft.json();
    const {data: privateDraft} = await service()
        .from("jobs")
        .select("status")
        .eq("id", publishedId)
        .single();
    expect(privateDraft?.status).toBe("draft");
    const review = page.getByRole("dialog", {name: "Ausschreibung prüfen"});
    await review.getByRole("button", {name: "In der Stellenbörse veröffentlichen"}).click();
    await expect(page.getByText("Auftrag in der Stellenbörse veröffentlicht.", {exact: true})).toBeVisible();
    const {data: job, error: jobError} = await service()
        .from("jobs")
        .select("id,status,job_sessions(*)")
        .eq("title", title)
        .single();
    expect(jobError).toBeNull();
    expect(job!.id).toBe(publishedId);
    expect(job!.status).toBe("published");
    // June times in Europe/Berlin are UTC+02:00. Compare the whole block
    // independently of the order PostgREST returns the child rows.
    expect(job!.job_sessions.map((session) => ({
        starts_at: new Date(session.starts_at).toISOString(),
        ends_at: new Date(session.ends_at).toISOString(),
    })).sort((a, b) => a.starts_at.localeCompare(b.starts_at))).toEqual(
        days.map((day, index) => ({
            starts_at: `${year}-06-${day}T${index === 1 ? "08:30" : "07:00"}:00.000Z`,
            ends_at: `${year}-06-${day}T${index === 1 ? "14:00" : "15:00"}:00.000Z`,
        })),
    );
    await page.goto(`/jobs/${publishedId}`);
    await expect(page.getByRole("heading", {name: title, exact: true})).toBeVisible();
    await expect(page.getByRole("heading", {name: "Durchführungszeitraum", exact: true})).toBeVisible();
    await expect(page.getByRole("heading", {name: "Auftragsdateien", exact: true})).toBeVisible();

    // Account invitations live on their own current-authority administration page.
    await page.goto("/admin/accounts");
    await page.getByRole("button", {name: "Benutzerkonto erstellen", exact: true}).click();
    const email = `ui-invite-${randomUUID()}@example.invalid`;
    await page.getByLabel("E-Mail", {exact: true}).fill(email);
    await page
        .getByLabel("Anzeigename", {exact: true})
        .fill("Fiktive UI-QA-Lehrkraft");
    const sendInvitation = page.getByRole("button", {name: "Einladung senden", exact: true});
    const inviteRole = page.getByLabel("Kontorolle", {exact: true});
    await expect(inviteRole).toBeEnabled();
    await expect(inviteRole).toHaveValue("");
    await expect(sendInvitation).toBeDisabled();
    await inviteRole.selectOption("lecturer");
    await sendInvitation.click();
    await expect(
        page
            .getByRole("status")
            .filter({hasText: "Die Einladung wurde versandt"}),
    ).toBeVisible();
    const {data: invitedAccounts} = await service().auth.admin.listUsers({
        perPage: 1000,
    });
    const invited = invitedAccounts!.users.find((user) => user.email === email);
    expect(invited).toBeTruthy();
    const {data: invitedRoles} = await service()
        .from("user_roles")
        .select("role")
        .eq("user_id", invited!.id);
    expect(invitedRoles!.map((role) => role.role)).toEqual(["lecturer"]);
    // Clear only this UUID email's disposable local reservation so repeated QA suites
    // do not consume the actor's five-invitations-per-15-minutes business quota.
    const cleanup = await service()
        .from("invitation_requests")
        .delete()
        .eq("email", email);
    expect(cleanup.error).toBeNull();
    await page.getByRole("dialog", {name: "Benutzerkonto erstellen", exact: true})
        .getByRole("button", {name: "Schließen", exact: true}).click();
    await a11y(page);
    await page.screenshot({
        path: `.local/screenshots/${testInfo.project.name}-admin.png`,
        fullPage: true,
    });
});

test("admin verifies self-selected expertise and suspends/reactivates a fictional lecturer with immediate RLS enforcement", async ({
                                                                                                                                       page,
                                                                                                                                   }, testInfo) => {
    const email = "lecturer03@example.invalid";
    const actor = await signInApi(email);
    await login(page, email);
    await page.goto("/profile");
    const topic = page.getByRole("checkbox", {name: /Wireshark/});
    if (await topic.isChecked()) {
        await topic.click();
        await expect(topic).not.toBeChecked();
    }
    await topic.click();
    await expect(topic).toBeChecked();
    const {data: topics} = await service()
        .from("topics")
        .select("id")
        .eq("label_en", "Wireshark")
        .single();
    await expect
        .poll(async () => {
            const {data} = await actor.client
                .from("lecturer_topics")
                .select("verified")
                .eq("topic_id", topics!.id)
                .single();
            return data?.verified;
        })
        .toBe(false);
    await signOut(page);
    await adminSession(page);
    await page.goto("/admin/people");
    await expect(page).toHaveURL(/\/people$/);
    await page.locator("#people-search").fill("Lea Sommer");
    await page.getByRole("link", {name: "Lea Sommer", exact: true}).click();
    await page.getByRole("button", {name: "Qualifikationen und Nachweise", exact: true}).click();
    const review = page.getByRole("form", {
        name: "Expertise prüfen: Wireshark",
        exact: true,
    });
    await review
        .getByLabel("Gültig bis (UTC)", {exact: true})
        .fill("2029-12-31T23:59");
    await review
        .getByRole("button", {name: "Expertise verifizieren", exact: true})
        .click();
    await expect(review.getByRole("status")).toContainText(
        "Die Verifizierung wurde gespeichert.",
    );
    const {data: verified, error} = await actor.client
        .from("lecturer_topics")
        .select("*")
        .eq("topic_id", topics!.id)
        .single();
    expect(error).toBeNull();
    expect(verified!.verified).toBe(true);
    expect(new Date(verified!.valid_until).toISOString()).toBe(
        "2029-12-31T23:59:00.000Z",
    );
    await page
        .getByRole("button", {name: "Zugang sperren", exact: true})
        .click();
    const confirm = page.getByRole("dialog", {
        name: "Zugang sperren",
        exact: true,
    });
    await confirm
        .getByRole("button", {name: "Kontostatus bestätigen", exact: true})
        .click();
    await expect(confirm).not.toBeVisible();
    await expect
        .poll(async () => {
            const {error} = await actor.client.from("jobs").select("id");
            return error?.code;
        })
        .toBe("42501");
    const forbidden = await actor.client.from("personal_events").insert({
        user_id: actor.user.id,
        title: "Suspended QA mutation",
        starts_at: "2030-03-01T09:00:00Z",
        ends_at: "2030-03-01T10:00:00Z",
    });
    expect(forbidden.error).toBeTruthy();
    await page
        .getByRole("button", {name: "Zugang aktivieren", exact: true})
        .click();
    const restore = page.getByRole("dialog", {
        name: "Zugang aktivieren",
        exact: true,
    });
    await restore
        .getByRole("button", {name: "Kontostatus bestätigen", exact: true})
        .click();
    await expect(restore).not.toBeVisible();
    await expect
        .poll(async () => {
            const {data} = await actor.client
                .from("profiles")
                .select("active")
                .eq("id", actor.user.id)
                .single();
            return data?.active;
        })
        .toBe(true);
    await a11y(page);
    await page.screenshot({
        path: `.local/screenshots/${testInfo.project.name}-people.png`,
        fullPage: true,
    });
});
