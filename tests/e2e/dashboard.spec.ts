/**
 * Browser workflows for the simplified dashboard and its scope-safe calendar destination.
 * Rendered workflows are checked in isolation; this does not replace manual device/platform acceptance.
 */
import { selectPortalPreference } from "./helpers/preferences";
import {expect, test} from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import {randomUUID} from "node:crypto";
import {actor, adminLogin, api, checked, login,} from "./helpers/accounts-support";

test.skip(
    process.env.PORTAL_TEST_MODE !== "1",
    "Dashboard fixture writes require the canonical disposable project.",
);

/** Creates a controlled private event for this actor to verify dashboard isolation. */
function appointment(user: string, title: string) {
    const start = new Date(Date.now() + 2 * 86400000);
    start.setUTCHours(10, 0, 0, 0);
    return {
        user_id: user,
        title,
        starts_at: start.toISOString(),
        ends_at: new Date(start.getTime() + 3600000).toISOString(),
        time_zone: "Europe/Berlin",
    };
}

test("dashboard keeps assignments and income prominent in both languages without duplicate private previews", async ({
                                                                                                                         page,
                                                                                                                     }, testInfo) => {
    test.setTimeout(90000);
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const teacher = await actor("Fictional dashboard lecturer", "lecturer");
    const peer = await actor("Fictional dashboard peer", "lecturer");
    const token = randomUUID().slice(0, 8);
    const ownTitle = `Private dashboard preparation ${token}`;
    const foreignTitle = `Foreign private preparation ${token}`;
    await checked(
        service
            .from("personal_events")
            .insert([
                appointment(teacher.id, ownTitle),
                appointment(peer.id, foreignTitle),
            ]),
    );
    const peerApi = api(process.env.SUPABASE_ANON_KEY!);
    await checked(
        peerApi.auth.signInWithPassword({
            email: peer.email,
            password: process.env.E2E_PASSWORD!,
        }),
    );
    const room = await checked(
        peerApi.rpc("create_dm", {p_user_id: teacher.id}),
    );
    await checked(
        peerApi.rpc("send_message", {
            p_room_id: room,
            p_body: `Fictional dashboard message ${token}`,
            p_client_id: randomUUID(),
        }),
    );
    const financialRequests: string[] = [];
    const financeRpcNames = new Set([
        "dashboard_financial_summary",
        "analytics_report",
        "commission_access",
        "commercial_access",
        "finance_earnings",
        "commission_report",
        "client_spend_summary",
    ]);
    page.on("response", (response) => {
        const request = response.request();
        const path = new URL(request.url()).pathname;
        const operation = path.split("/").at(-1);
        if (request.method() === "POST" && operation && path.includes("/rpc/") && financeRpcNames.has(operation)) {
            if (operation === "dashboard_financial_summary" && response.status() === 404 && request.postDataJSON()?.p_projection === "inputs")
                return;
            financialRequests.push(operation);
        }
    });
    const financialResponse = page.waitForResponse(
        (response) => response.request().method() === "POST" &&
            new URL(response.url()).pathname.endsWith("/rpc/dashboard_financial_summary") &&
            !(response.status() === 404 && response.request().postDataJSON()?.p_projection === "inputs"),
    );
    await login(page, teacher.email);
    const totals = await financialResponse;
    expect(totals.ok()).toBe(true);
    expect(await totals.json()).toEqual([]);
    await expect(page.getByRole("region", {name: "Meine nächsten Einsätze"})).toBeVisible();
    await expect(page.getByRole("heading", {name: "Einnahmen diesen Monat"})).toBeVisible();
    const outlook = page.getByRole("link", {name: /^Monatsausblick/});
    await expect(outlook).toHaveAttribute("href", "/finance");
    await expect(outlook).toContainText("Geplanter Unterricht");
    await expect(page.locator(".dashboard-metrics > a")).toHaveCount(4);
    const teachingDay = page.locator(".dashboard-teaching-details");
    await expect(teachingDay).toHaveAttribute("open", "");
    await expect.poll(() => teachingDay.locator("summary").evaluate((summary) => summary.getBoundingClientRect().height)).toBeGreaterThanOrEqual(44);
    for (const regionalTitle of ["Mein Kalender im Blick", "Nachrichten & Meldungen", "Meine offenen Vertragsbestätigungen", "Verwaltung: nächste Schritte"]) {
        await expect(page.getByRole("region", {name: regionalTitle, exact: true})).toHaveCount(0);
    }
    await expect(page.getByText(ownTitle, {exact: true})).toHaveCount(0);
    await expect(page.getByText(foreignTitle, {exact: true})).toHaveCount(0);
    await expect.poll(() => [...financialRequests].sort()).toEqual(["analytics_report", "dashboard_financial_summary"]);

    await page.goto("/files");
    const filename = `Dashboard-${token}.txt`;
    await page
        .getByRole("button", {name: "Datei hochladen", exact: true})
        .click();
    const upload = page.getByRole("dialog");
    await upload.getByLabel("Datei auswählen", {exact: true}).setInputFiles({
        name: filename,
        mimeType: "text/plain",
        buffer: Buffer.from("Fictional dashboard course handout."),
    });
    await upload
        .getByRole("button", {name: "Datei hochladen", exact: true})
        .click();
    await expect(upload).not.toBeVisible({timeout: 45000});
    await expect(
        page
            .getByRole("listitem")
            .filter({has: page.getByText(filename, {exact: true})})
            .getByText("Format geprüft", {exact: true}),
    ).toBeVisible();
    await page.goto("/");
    await expect(page.getByRole("region", {name: "Zuletzt hinzugefügte Dateien", exact: true})).toHaveCount(0);
    await expect(page.getByText(filename, {exact: true})).toHaveCount(0);
    await page.goto("/calendar");
    await expect(page.getByText(ownTitle, {exact: true}).first()).toBeVisible();
    await expect(page.getByText(foreignTitle, {exact: true})).toHaveCount(0);

    await page.goto("/");
    await page.emulateMedia({reducedMotion: "reduce"});
    await selectPortalPreference(page, "language", "en");
    await selectPortalPreference(page, "theme", "dark");
    await expect(page.getByRole("region", {name: "My next assignments"})).toBeVisible();
    await expect(page.getByRole("heading", {name: "Income received this month"})).toBeVisible();
    await page.evaluate(() => document.fonts.ready);
    expect(
        await page.evaluate(
            () => document.documentElement.scrollWidth <= innerWidth + 1,
        ),
    ).toBe(true);
    const scan = await new AxeBuilder({page})
        .withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"])
        .analyze();
    expect(
        scan.violations.map((violation) => ({
            id: violation.id,
            nodes: violation.nodes.map((node) => node.target),
        })),
    ).toEqual([]);
    await page.screenshot({
        path: `.local/screenshots/${testInfo.project.name}-dashboard-activity.png`,
        fullPage: true,
    });
});

test("password-only authentication management follow-ups never include another lecturer's private calendar", async ({
                                                                                                                        page,
                                                                                                                    }) => {
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const manager = await actor("Fictional dashboard administrator", "admin");
    const peer = await actor("Fictional dashboard private lecturer", "lecturer");
    const token = randomUUID().slice(0, 8);
    const ownTitle = `Manager private preparation ${token}`;
    const foreignTitle = `Hidden lecturer private preparation ${token}`;
    await checked(
        service
            .from("personal_events")
            .insert([
                appointment(manager.id, ownTitle),
                appointment(peer.id, foreignTitle),
            ]),
    );
    await adminLogin(page, manager);
    await page.goto("/");
    await expect(
        page.getByRole("region", {
            name: "Verwaltung: nächste Schritte",
            exact: true,
        }),
    ).toBeVisible();
    await expect(page.getByText(ownTitle, {exact: true})).toHaveCount(0);
    await page.goto("/calendar");
    await expect(page.getByText(ownTitle, {exact: true}).first()).toBeVisible();
    await expect(page.getByText(foreignTitle, {exact: true})).toHaveCount(0);
    await expect(
        page.getByRole("region", {
            name: "Meine offenen Vertragsbestätigungen",
            exact: true,
        }),
    ).toHaveCount(0);
});
