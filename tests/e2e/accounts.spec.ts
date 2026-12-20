/**
 * Browser workflows for account roles, scoped invitations and confirmed status changes.
 * Rendered workflows are checked in isolation; this does not replace manual device/platform acceptance.
 */
import { selectPortalPreference } from "./helpers/preferences";
import {expect, test} from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import {randomUUID} from "node:crypto";
import {actor, adminLogin, api, checked, login,} from "./helpers/accounts-support";

test.skip(
    process.env.PORTAL_TEST_MODE !== "1",
    "Account workflows only run in isolated ./portal test.",
);
test("individual account roles, scoped invitations and linked status management use real API confirmation", async ({
                                                                                                                       page,
                                                                                                                       browser,
                                                                                                                   }, testInfo) => {
    test.setTimeout(120000);
    const suffix = randomUUID().slice(0, 8),
        admin = await actor(`Account Admin ${suffix}`, "admin"),
        teacher = await actor(`Account Teacher ${suffix}`, "lecturer");
    await adminLogin(page, admin);
    await page.goto("/admin/accounts");
    await expect(
        page.getByRole("heading", {name: "Konten & Zugänge", exact: true}),
    ).toBeVisible();
    const invite = page.getByRole("button", {name: "Benutzerkonto erstellen", exact: true});
    const inviteDialog = page.getByRole("dialog", {name: "Benutzerkonto erstellen", exact: true});
    const inviteForm = inviteDialog.getByRole("form", {name: "Konto einladen", exact: true});
    await expect(invite).toBeVisible();
    await expect(page.getByText("Konto einladen", {exact: true})).toHaveCount(0);
    await expect(inviteForm).toBeHidden();
    const search = page.getByRole("searchbox", {
        name: "Konten suchen",
        exact: true,
    });
    const searchRequests: string[] = [];
    const recordSearch = (request: {url: () => string}) => {
        const url = new URL(request.url());
        const searchTerm = url.searchParams.get("q");
        if (searchTerm && url.pathname.endsWith("/accounts/v1/users"))
            searchRequests.push(searchTerm);
    };
    page.on("request", recordSearch);
    const searched = page.waitForResponse((response) => {
        const url = new URL(response.url());
        return url.pathname.endsWith("/accounts/v1/users")
            && url.searchParams.get("q") === teacher.name && response.ok();
    });
    await search.pressSequentially(teacher.name);
    await searched;
    page.off("request", recordSearch);
    expect(searchRequests).toEqual([teacher.name]);
    await expect(search).toBeFocused();
    // A debounced search can still display other accounts when the action is found.
    const teacherRow = page.getByRole("listitem").filter({
        has: page.getByText(teacher.email, {exact: true}),
    });
    const roleEdit = teacherRow.getByRole("button", {
            name: "Rollen bearbeiten",
            exact: true,
        }),
        deleteAction = teacherRow.getByRole("button", {
            name: `Endgültig löschen: ${teacher.name}`,
            exact: true,
        });
    await expect(roleEdit).toBeVisible();
    await expect(deleteAction).toBeVisible();
    await expect(teacherRow.locator(".public-user-id code")).toHaveText(
        /^LV-[0-9A-F]{4}(?:-[0-9A-F]{4}){4}$/,
    );
    const initialViewport = page.viewportSize();
    for (const width of [390, 768, 1280, 1920]) {
        await page.setViewportSize({width, height: 900});
        const group = teacherRow.locator(".account-list-actions"),
            groupBox = await group.boundingBox(),
            deleteBox = await deleteAction.boundingBox(),
            roleBox = await roleEdit.boundingBox();
        expect(groupBox).not.toBeNull();
        expect(deleteBox).not.toBeNull();
        expect(roleBox).not.toBeNull();
        // Playwright reports x/y/width/height rather than DOMRect.right.
        expect(groupBox!.x + groupBox!.width).toBeLessThanOrEqual(width + 1);
        expect(deleteBox!.x + deleteBox!.width).toBeLessThanOrEqual(width + 1);
        expect(Math.abs(deleteBox!.x + deleteBox!.width - groupBox!.x - groupBox!.width)).toBeLessThanOrEqual(1);
        expect(roleBox!.x + roleBox!.width).toBeLessThanOrEqual(width + 1);
        const overlap =
            deleteBox!.x < roleBox!.x + roleBox!.width &&
            roleBox!.x < deleteBox!.x + deleteBox!.width &&
            deleteBox!.y < roleBox!.y + roleBox!.height &&
            roleBox!.y < deleteBox!.y + deleteBox!.height;
        expect(overlap).toBe(false);
    }
    if (initialViewport) await page.setViewportSize(initialViewport);
    await roleEdit.focus();
    await page.keyboard.press("Enter");
    const roleDialog = page.getByRole("dialog", {
        name: "Rollen bearbeiten",
        exact: true,
    });
    await expect(
        roleDialog.getByLabel("Administration", {exact: true}),
    ).toBeVisible();
    await expect(
        roleDialog.getByLabel("Plattformmanagement", {exact: true}),
    ).toBeVisible();
    const learnerRole = roleDialog.getByLabel("Kursteilnehmer:in", {exact: true});
    await expect(learnerRole).toBeVisible();
    await expect(learnerRole).not.toBeChecked();
    await expect(roleDialog.getByLabel("Gast", {exact: true})).toHaveAccessibleDescription(/Eigenes Profil und Einstellungen/);
    const roleViewport = page.viewportSize();
    for (const width of [390, 1280]) {
        await page.setViewportSize({width, height: 900});
        const dialogBox = await roleDialog.boundingBox();
        expect(dialogBox!.x).toBeGreaterThanOrEqual(0);
        expect(dialogBox!.x + dialogBox!.width).toBeLessThanOrEqual(width);
        expect(await roleDialog.locator(".dialog-body").evaluate((body) => body.scrollWidth - body.clientWidth)).toBeLessThanOrEqual(1);
    }
    if (roleViewport) await page.setViewportSize(roleViewport);
    await roleDialog.getByLabel("Senior-Dozent:in", {exact: true}).check();
    await learnerRole.check();
    await roleDialog
        .getByRole("button", {name: "Rollen speichern", exact: true})
        .click();
    const confirmation = page.getByRole("dialog", {
        name: `Rollen für ${teacher.name} ändern?`,
        exact: true,
    });
    await confirmation
        .getByRole("button", {name: "Rollen speichern", exact: true})
        .click();
    await expect(confirmation).not.toBeVisible();
    await expect(
        page.getByRole("status").filter({hasText: "Rollen wurden gespeichert."}),
    ).toBeVisible();
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const actualRoles = await checked(
        service.from("user_roles").select("role").eq("user_id", teacher.id),
        {requireData: true},
    );
    expect(actualRoles.map((row) => row.role).sort()).toEqual([
        "lecturer",
        "participant",
        "senior_lecturer",
    ]);
    await teacherRow.getByRole("button", {name: teacher.name, exact: true}).click();
    const details = page.getByRole("dialog", {name: "Kontodetails", exact: true});
    await expect(details.getByLabel("Anzeigename", {exact: true})).toHaveValue(teacher.name);
    await details.getByRole("button", {name: "Person & Expertise", exact: true}).click();
    await expect(details.getByRole("heading", {name: "Dozentenhonorar", exact: true})).toBeVisible();
    await expect(details.getByRole("heading", {name: teacher.name, exact: true})).toBeVisible();
    await expect(page).toHaveURL(/\/admin\/accounts$/);
    await page.keyboard.press("Escape");
    await expect(details).toBeHidden();
    await invite.press("Enter");
    await expect(inviteForm).toBeVisible();
    await page
        .getByLabel("Kontorolle", {exact: true})
        .selectOption("senior_lecturer");
    const email = `account-ui-invite-${suffix}@example.invalid`;
    await inviteForm.getByLabel("E-Mail", {exact: true}).fill(email);
    await inviteForm.getByLabel("Anzeigename", {exact: true}).fill(`Invited Lecturer ${suffix}`);
    await page
        .getByRole("button", {name: "Einladung senden", exact: true})
        .click();
    await expect(
        page.getByRole("status").filter({hasText: /Einladung.*versandt/}),
    ).toBeVisible({timeout: 30000});
    const invited = (
        await checked(service.auth.admin.listUsers({perPage: 1000}))
    ).users.find((user) => user.email === email);
    expect(invited).toBeTruthy();
    expect(
        (
            await checked(
                service.from("user_roles").select("role").eq("user_id", invited!.id),
                {requireData: true},
            )
        ).map((row) => row.role),
    ).toEqual(["senior_lecturer"]);
    await inviteDialog.getByRole("button", {name: "Schließen"}).click();
    const lecturerContext = await browser.newContext({
        baseURL: process.env.E2E_BASE_URL!,
        viewport: testInfo.project.use.viewport,
        isMobile: testInfo.project.use.isMobile,
        hasTouch: testInfo.project.use.hasTouch,
    });
    try {
        const lecturerPage = await lecturerContext.newPage();
        await login(lecturerPage, teacher.email);
        for (const path of ["/admin/accounts", "/clients", "/client/finance/accounting"]) {
            await lecturerPage.goto(path);
            await expect(lecturerPage.getByRole("heading", {
                name: "Diese Seite wurde nicht gefunden.", exact: true,
            })).toBeVisible();
            expect(new URL(lecturerPage.url()).pathname).toBe(path);
        }
        await expect(
            lecturerPage.getByText(admin.email, {exact: true}),
        ).toHaveCount(0);
    } finally {
        await lecturerContext.close();
    }
    await selectPortalPreference(page, "language", "en");
    await expect(
        page.getByRole("heading", {name: "Accounts & access", exact: true}),
    ).toBeVisible();
    await selectPortalPreference(page, "language", "de");
    await page.evaluate(() => document.fonts.ready);
    const scan = await new AxeBuilder({page})
        .withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"])
        .analyze();
    expect(
        scan.violations.map((item) => ({
            id: item.id,
            nodes: item.nodes.map((node) => node.target),
        })),
    ).toEqual([]);
    expect(
        await page.evaluate(
            () => document.documentElement.scrollWidth <= innerWidth,
        ),
    ).toBe(true);
    await page.screenshot({
        path: `.local/screenshots/${testInfo.project.name}-accounts.png`,
        fullPage: true,
    });
});

test("administrator combines own roles and delegates company, lecturer and participant access as management", async ({page}) => {
    test.setTimeout(75000);
    const suffix = randomUUID().slice(0, 8);
    const admin = await actor(`Fictional self-admin ${suffix}`, "admin");
    const participant = await actor(`Fictional learner ${suffix}`, "participant");
    const company = {id: randomUUID(), name: `Fictional training company ${suffix}`};
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    await checked(service.from("organisations").insert(company));
    await adminLogin(page, admin);
    await page.goto("/admin/accounts");
    const search = page.getByRole("searchbox", {name: "Konten suchen", exact: true});
    const saveRoles = async (dialogName: string, person: string) => {
        const editor = page.getByRole("dialog", {name: dialogName, exact: true});
        await editor.getByRole("button", {name: "Rollen speichern", exact: true}).click();
        const confirmation = page.getByRole("dialog", {name: `Rollen für ${person} ändern?`, exact: true});
        await confirmation.getByRole("button", {name: "Rollen speichern", exact: true}).click();
        await expect(confirmation).not.toBeVisible();
        await expect(editor).not.toBeVisible();
    };
    await search.fill(admin.email);
    const own = page.getByRole("button", {name: "Meine Rollen", exact: true});
    await own.click();
    const ownEditor = page.getByRole("dialog", {name: "Meine Rollen", exact: true});
    await expect(ownEditor.getByLabel("Administration", {exact: true})).toBeChecked();
    for (const label of ["Plattformmanagement", "Dozent:in", "Kursteilnehmer:in", "Unternehmen"])
        await ownEditor.getByLabel(label, {exact: true}).check();
    await ownEditor.getByLabel("Zugeordnetes Unternehmen", {exact: true}).selectOption(company.id);
    await saveRoles("Meine Rollen", admin.name);

    const rolesOf = async (userId: string) =>
        (await checked(service.from("user_roles").select("role").eq("user_id", userId), {requireData: true}))
            .map(({role}) => role).sort();
    const membersOf = async (userId: string) =>
        (await checked(service.from("client_organisation_memberships").select("organisation_id")
            .eq("user_id", userId).is("removed_at", null), {requireData: true}))
            .map(({organisation_id}) => organisation_id);
    expect(await rolesOf(admin.id)).toEqual(["admin", "client", "lecturer", "management", "participant"]);
    expect(await membersOf(admin.id)).toEqual([company.id]);

    // Self-role updates can remount the account list after roles/permissions refetch;
    // bound each attempt so a mid-click remount retries the search cleanly.
    await expect(async () => {
        await search.fill(admin.email, {timeout: 2500});
        await expect(page.locator(".account-list > li")).toHaveCount(1, {timeout: 2500});
        await own.click({timeout: 2500});
        await expect(ownEditor.getByLabel("Administration", {exact: true})).toBeVisible({timeout: 2500});
    }).toPass({timeout: 20_000});
    await ownEditor.getByLabel("Administration", {exact: true}).uncheck();
    await saveRoles("Meine Rollen", admin.name);
    expect(await rolesOf(admin.id)).toEqual(["client", "lecturer", "management", "participant"]);
    await expect(own).toHaveCount(0);

    const participantCard = page.locator(".account-list > li").filter({
        has: page.getByText(participant.email, {exact: true}),
    });
    const otherEditor = page.getByRole("dialog", {name: "Rollen bearbeiten", exact: true});
    await expect(async () => {
        await search.fill(participant.email, {timeout: 2500});
        await expect(participantCard).toHaveCount(1, {timeout: 2500});
        await participantCard.getByRole("button", {name: "Rollen bearbeiten", exact: true}).click({timeout: 2500});
        await expect(otherEditor.getByLabel("Kursteilnehmer:in", {exact: true})).toBeVisible({timeout: 2500});
    }).toPass({timeout: 20_000});
    await expect(otherEditor.getByLabel("Administration", {exact: true})).toHaveCount(0);
    await expect(otherEditor.getByLabel("Plattformmanagement", {exact: true})).toHaveCount(0);
    await expect(otherEditor.getByLabel("Kursteilnehmer:in", {exact: true})).toBeChecked();
    await otherEditor.getByLabel("Unternehmen", {exact: true}).check();
    await otherEditor.getByLabel("Dozent:in", {exact: true}).check();
    await otherEditor.getByLabel("Zugeordnetes Unternehmen", {exact: true}).selectOption(company.id);
    await saveRoles("Rollen bearbeiten", participant.name);
    expect(await rolesOf(participant.id)).toEqual(["client", "lecturer", "participant"]);
    expect(await membersOf(participant.id)).toEqual([company.id]);
    await participantCard.getByRole("button", {name: participant.name, exact: true}).click();
    const companyDetails = page.getByRole("dialog", {name: "Kontodetails", exact: true});
    await companyDetails.getByRole("button", {name: "Organisationszugriff entziehen", exact: true}).click();
    await expect.poll(() => membersOf(participant.id)).toEqual([]);
    await companyDetails.getByRole("searchbox", {name: "Organisationen suchen", exact: true}).fill(company.name);
    await companyDetails.getByLabel("Zugeordnetes Unternehmen", {exact: true}).selectOption(company.id);
    await companyDetails.getByRole("button", {name: "Organisation zuordnen", exact: true}).click();
    await expect.poll(() => membersOf(participant.id)).toEqual([company.id]);
    expect(await rolesOf(participant.id)).toEqual(["client", "lecturer", "participant"]);
});

test("creates a company from either entry point and links an invited account", async ({page}) => {
    test.setTimeout(90000);
    const suffix = randomUUID().slice(0, 8);
    const admin = await actor(`Fictional onboarding admin ${suffix}`, "admin");
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const prefilledEmail = `company-prefilled-${suffix}@example.invalid`;
    const inviteEmail = `company-invited-${suffix}@example.invalid`;
    const prefilledName = `Fictional prefilled company ${suffix}`;
    const inviteName = `Fictional invited company ${suffix}`;

    await adminLogin(page, admin);
    await page.goto("/admin/clients");
    await page.getByRole("link", {name: "Unternehmen mit Zugang anlegen"}).click();
    const dialog = page.getByRole("dialog", {name: "Benutzerkonto erstellen"});
    await expect(dialog.getByLabel("Kontorolle")).toHaveValue("client");
    await expect(dialog.getByLabel("Zugeordnetes Unternehmen")).toHaveValue("new-organisation");
    await dialog.getByLabel("Anzeigename").fill(`Fictional company contact ${suffix}`);
    await dialog.getByLabel("E-Mail").fill(prefilledEmail);
    await dialog.getByLabel("Name der Organisation").fill(prefilledName);
    await dialog.getByRole("button", {name: "Einladung senden"}).click();
    await expect(dialog.getByRole("status").filter({hasText: /Einladung.*versandt/})).toBeVisible();
    await dialog.getByRole("button", {name: "Schließen"}).click();

    await page.getByRole("button", {name: "Benutzerkonto erstellen", exact: true}).click();
    const invite = page.getByRole("form", {name: "Konto einladen", exact: true});
    await invite.getByLabel("Anzeigename").fill(`Fictional invited contact ${suffix}`);
    await invite.getByLabel("E-Mail").fill(inviteEmail);
    await invite.getByLabel("Kontorolle").selectOption("client");
    await invite.getByLabel("Zugeordnetes Unternehmen").selectOption("new-organisation");
    await invite.getByLabel("Name der Organisation").fill(inviteName);
    await invite.getByRole("button", {name: "Einladung senden"}).click();
    await expect(invite.getByRole("status").filter({hasText: /Einladung.*versandt/})).toBeVisible();

    const users = (await checked(service.auth.admin.listUsers({perPage: 1000}))).users;
    for (const [email, name] of [[prefilledEmail, prefilledName], [inviteEmail, inviteName]]) {
        const profile = users.find((user) => user.email === email);
        expect(profile).toBeDefined();
        const organisations = await checked(
            service.from("organisations").select("id").eq("name", name).is("archived_at", null),
            {requireData: true},
        );
        expect(organisations).toHaveLength(1);
        const memberships = await checked(
            service.from("client_organisation_memberships").select("organisation_id")
                .eq("user_id", profile!.id).is("removed_at", null),
            {requireData: true},
        );
        expect(memberships.map(({organisation_id}) => organisation_id)).toEqual([organisations[0].id]);
    }

    await page.goto("/admin/clients");
    await page.getByRole("button", {name: prefilledName, exact: true}).click();
    const employees = page.getByRole("region", {name: "Mitarbeitendenkonten", exact: true});
    await expect(employees.getByText(prefilledEmail, {exact: true})).toBeVisible();
    await employees.getByRole("link", {name: "Mitarbeitendenkonto anlegen", exact: true}).click();
    await expect(dialog.getByLabel("Zugeordnetes Unternehmen").locator("option:checked")).toHaveText(prefilledName);
    await expect(dialog.getByLabel("Name der Organisation")).toHaveCount(0);
});

test("requires a new company selection when a prefilled company is archived", async ({page}) => {
    const suffix = randomUUID().slice(0, 8);
    const admin = await actor(`Fictional account administrator ${suffix}`, "admin");
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const archived = randomUUID(), active = randomUUID();
    const email = `company-reselection-${suffix}@example.invalid`;
    await checked(service.from("organisations").insert([
        {id: archived, name: `Fictional archived company ${suffix}`, archived_at: new Date().toISOString()},
        {id: active, name: `Fictional active company ${suffix}`},
    ]));
    await adminLogin(page, admin);
    await page.goto(`/admin/accounts?company=${archived}`);
    const dialog = page.getByRole("dialog", {name: "Benutzerkonto erstellen", exact: true});
    await dialog.getByLabel("Anzeigename").fill(`Fictional contact ${suffix}`);
    await dialog.getByLabel("E-Mail").fill(email);
    const company = dialog.getByLabel("Zugeordnetes Unternehmen");
    await expect(company).toHaveValue("");
    await expect(company).toHaveAccessibleDescription(/ausgewählte Unternehmen.*nicht/);
    const create = dialog.getByRole("button", {name: "Einladung senden", exact: true});
    await expect(create).toBeDisabled();
    await company.selectOption(active);
    await expect(dialog.getByLabel("E-Mail")).toHaveValue(email);
    await create.click();
    await expect(dialog.getByRole("status").filter({hasText: /Einladung.*versandt/})).toBeVisible();

    const membership = await checked(service.from("client_organisation_memberships")
        .select("user_id,organisation_id").eq("organisation_id", active).single(), {requireData: true});
    expect(membership.organisation_id).toBe(active);
    const user = await checked(service.auth.admin.getUserById(membership.user_id), {requireData: true});
    expect(user.user?.email).toBe(email);
});

test("still sends a lecturer invitation when company access cannot be loaded", async ({page}) => {
    const suffix = randomUUID().slice(0, 8);
    const admin = await actor(`Fictional invitation administrator ${suffix}`, "admin");
    const email = `lecturer-without-company-${suffix}@example.invalid`;
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    await adminLogin(page, admin);
    const companyAccess = "**/rest/v1/rpc/commission_access";
    let failedReads = 0;
    await page.route(companyAccess, async (route) => {
        if (route.request().method() !== "POST") return route.continue();
        failedReads++;
        await route.fulfill({
            status: 503,
            headers: {"access-control-allow-origin": new URL(page.url()).origin},
            json: {code: "57014", message: "Fictional test read unavailable"},
        });
    });
    await page.goto("/admin/accounts");
    await page.getByRole("button", {name: "Benutzerkonto erstellen", exact: true}).click();
    const invite = page.getByRole("form", {name: "Konto einladen", exact: true});
    await invite.getByLabel("Anzeigename").fill(`Fictional lecturer ${suffix}`);
    await invite.getByLabel("E-Mail").fill(email);
    await invite.getByLabel("Kontorolle").selectOption("lecturer");
    await expect.poll(() => failedReads).toBeGreaterThan(0);
    await invite.getByRole("button", {name: "Einladung senden"}).click();
    await expect(invite.getByRole("status").filter({hasText: /Einladung.*versandt/})).toBeVisible();
    const {users} = await checked(service.auth.admin.listUsers({perPage: 1000}));
    const user = users.find((row) => row.email === email);
    expect(user).toBeDefined();
    const roles = await checked(service.from("user_roles").select("role").eq("user_id", user!.id), {requireData: true});
    expect(roles).toEqual([{role: "lecturer"}]);
});

test("refreshes a stale role editor without dropping a second administrator's change", async ({page}) => {
    const suffix = randomUUID().slice(0, 8);
    const editor = await actor(`Fictional role editor ${suffix}`, "admin");
    const other = await actor(`Fictional concurrent role editor ${suffix}`, "admin");
    const teacher = await actor(`Fictional managed lecturer ${suffix}`, "lecturer");
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const concurrent = api(process.env.SUPABASE_ANON_KEY!);
    await checked(concurrent.auth.signInWithPassword({email: other.email, password: process.env.E2E_PASSWORD!}), {requireData: true});
    await adminLogin(page, editor);
    await page.goto(`/admin/accounts?user=${teacher.id}`);
    await page.getByRole("dialog", {name: "Kontodetails", exact: true})
        .getByRole("button", {name: "Rollen bearbeiten", exact: true}).click();
    const roles = page.getByRole("dialog", {name: "Rollen bearbeiten", exact: true});
    await roles.getByRole("checkbox", {name: "Kursteilnehmer:in", exact: true}).check();
    await checked(concurrent.rpc("set_account_roles", {p_user_id: teacher.id, p_roles: ["lecturer", "guest"]}));

    await roles.getByRole("button", {name: "Rollen speichern", exact: true}).click();
    const confirm = page.getByRole("dialog", {name: `Rollen für ${teacher.name} ändern?`, exact: true});
    const stale = page.waitForResponse((response) =>
        response.request().method() === "PUT" && response.url().endsWith(`/users/${teacher.id}/roles`));
    await confirm.getByRole("button", {name: "Rollen speichern", exact: true}).click();
    expect((await stale).status()).toBe(409);
    const currentRoles = async () =>
        (await checked(service.from("user_roles").select("role").eq("user_id", teacher.id), {requireData: true}))
            .map(({role}) => role).sort();
    expect(await currentRoles()).toEqual(["guest", "lecturer"]);

    await confirm.getByRole("button", {name: "Aktuelle Rollen laden", exact: true}).click();
    await expect(roles.getByRole("checkbox", {name: "Gast", exact: true})).toBeChecked();
    await expect(roles.getByRole("checkbox", {name: "Kursteilnehmer:in", exact: true})).toBeChecked();
    await roles.getByRole("button", {name: "Rollen speichern", exact: true}).click();
    await confirm.getByRole("button", {name: "Rollen speichern", exact: true}).click();
    await expect(confirm).toBeHidden();
    expect(await currentRoles()).toEqual(["guest", "lecturer", "participant"]);
});
