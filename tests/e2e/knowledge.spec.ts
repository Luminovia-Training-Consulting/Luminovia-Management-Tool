/**
 * Legacy article API and browser forum moderation on the disposable stack.
 * Rendered workflows are checked in isolation; this does not replace manual device/platform acceptance.
 */
import {expect, type Page, test} from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import {createClient} from "@supabase/supabase-js";
import {randomUUID} from "node:crypto";
import {assertPasswordOnly, checked, login as signIn} from "./helpers/accounts-support";

test.skip(
    process.env.PORTAL_TEST_MODE !== "1",
    "Knowledge writes run only in the isolated ./portal test stack.",
);

/** Creates an SDK test client; each account session must be signed in explicitly. */
function client(key: string) {
    const url = process.env.SUPABASE_URL!;
    if (!["127.0.0.1", "localhost", "[::1]"].includes(new URL(url).hostname))
        throw new Error("Knowledge fixtures require loopback isolation.");
    return createClient(url, key, {
        auth: {persistSession: false, autoRefreshToken: false},
    });
}

/** Creates the administrative fixture client; its key stays outside the browser application. */
const service = () => client(process.env.SUPABASE_SERVICE_ROLE_KEY!);

interface Account {
    id: string;
    email: string;
    name: string;
}

/** Creates a fictional actor for separate browser/API sessions and later scoped cleanup. */
async function account(
    role: "lecturer" | "admin",
    label: string,
): Promise<Account> {
    const tag = randomUUID().slice(0, 8);
    const email = `knowledge-${label}-${tag}@example.invalid`;
    const name = `Knowledge QA ${label} ${tag}`;
    const result = await service().auth.admin.createUser({
        email,
        password: process.env.E2E_PASSWORD!,
        email_confirm: true,
    });
    expect(result.error).toBeNull();
    const id = result.data.user!.id;
    expect(
        (
            await service()
                .from("profiles")
                .update({display_name: name, locale: "de"})
                .eq("id", id)
        ).error,
    ).toBeNull();
    expect(
        (await service().from("user_roles").insert({user_id: id, role})).error,
    ).toBeNull();
    return {id, email, name};
}

/** Signs this test actor in through the visible form and waits for confirmed navigation. */
async function login(page: Page, user: Account) {
    await signIn(page, user.email);
}

/** Checks the rendered state with axe; this does not replace manual accessibility acceptance. */
async function a11y(page: Page) {
    await page.evaluate(() => document.fonts.ready);
    const result = await new AxeBuilder({page})
        .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
        .analyze();
    expect(
        result.violations.map((item) => ({
            id: item.id,
            nodes: item.nodes.map((node) => ({
                target: node.target,
                summary: node.failureSummary,
            })),
        })),
    ).toEqual([]);
}

async function apiFor(user: Account) {
    const connection = client(process.env.SUPABASE_ANON_KEY!);
    await checked(connection.auth.signInWithPassword({
        email: user.email,
        password: process.env.E2E_PASSWORD!,
    }));
    return connection;
}

test("legacy article API retains publication, private revisions and literal code", async () => {
    const author = await account("lecturer", "Author");
    const reader = await account("lecturer", "Reader");
    const admin = await account("admin", "Editor");
    const [authorApi, readerApi, adminApi] = await Promise.all([author, reader, admin].map(apiFor));
    await assertPasswordOnly(adminApi);
    const [category] = await checked(authorApi.rpc("knowledge_categories", {p_kind: "wiki"}));
    const title = `Python Wissen ${randomUUID().slice(0, 8)}`;
    const content = {type: "doc", content: [{
        type: "codeBlock", attrs: {language: "python"},
        content: [{type: "text", text: 'print("Hallo Luminovia")\n# <script>bleibt Text</script>'}],
    }]};
    const first = {
        p_id: null, p_title: title, p_locale: "de", p_category_id: category.id,
        p_content: content, p_status: "draft", p_expected_version: null,
    };
    const original = await checked(authorApi.rpc("save_wiki_page", first));
    const id = original.page_id;
    expect((await readerApi.rpc("wiki_page", {p_id: id})).error).toBeTruthy();
    const published = await checked(adminApi.rpc("save_wiki_page", {
        ...first, p_id: id, p_status: "published", p_expected_version: original.version,
    }));
    expect(await checked(readerApi.rpc("wiki_page", {p_id: id}))).toMatchObject({title, content});
    const draftTitle = `${title} Entwurf`;
    await checked(authorApi.rpc("save_wiki_page", {
        ...first, p_id: id, p_title: draftTitle, p_expected_version: published.version,
    }));
    expect(await checked(authorApi.rpc("wiki_page", {p_id: id}))).toMatchObject({title: draftTitle});
    expect(await checked(readerApi.rpc("wiki_page", {p_id: id}))).toMatchObject({title});
    const history = await checked(authorApi.rpc("wiki_page_history", {p_id: id}));
    expect(history).toHaveLength(3);
});

test("legacy article template references preserve current template permissions", async () => {
    const editor = await account("admin", "TemplateLinkEditor");
    const reader = await account("lecturer", "TemplateLinkReader");
    const [editorApi, readerApi] = await Promise.all([editor, reader].map(apiFor));
    const template = {
        id: randomUUID(),
        title: `Fictional unpublished template ${randomUUID().slice(0, 8)}`,
    };
    await checked(service().from("course_templates").insert(template));
    const [category] = await checked(editorApi.rpc("knowledge_categories", {p_kind: "wiki"}));
    const title = `Fictional template reference ${randomUUID().slice(0, 8)}`;
    const first = {
        p_id: null, p_title: title, p_locale: "de", p_category_id: category.id,
        p_content: {type: "doc", content: [{type: "paragraph", content: [{
            type: "text", text: "Customer-neutral course reference test.",
        }]}]},
        p_status: "draft", p_expected_version: null,
    };
    const draft = await checked(editorApi.rpc("save_wiki_page", first));
    const id = draft.page_id;
    await checked(editorApi.rpc("manage_wiki_course_template", {
        p_page_id: id, p_revision: draft.version, p_template_id: template.id, p_remove: false,
    }));
    expect(await checked(editorApi.rpc("wiki_course_templates", {p_page_id: id}))).toEqual([
        expect.objectContaining({template_id: template.id, title: template.title}),
    ]);
    await checked(editorApi.rpc("save_wiki_page", {
        ...first, p_id: id, p_status: "published", p_expected_version: draft.version,
    }));
    expect(await checked(readerApi.rpc("wiki_page", {p_id: id}))).toMatchObject({title});
    expect(await checked(readerApi.rpc("wiki_course_templates", {p_page_id: id}))).toEqual([]);
});

test("forum supports real rich-text discussion, accepted answers, reports and role-authorized moderation", async ({
                                                                                                                      page,
                                                                                                                      browser,
                                                                                                                  }, testInfo) => {
    test.setTimeout(100_000);
    const owner = await account("lecturer", "Question");
    const replier = await account("lecturer", "Answer");
    const admin = await account("admin", "Moderator");
    await login(page, owner);
    await page.goto("/forum");
    await page
        .getByRole("button", {name: "Diskussion starten", exact: true})
        .click();
    const title = `Linux Frage ${randomUUID().slice(0, 8)}`;
    await page.getByLabel("Titel", {exact: true}).fill(title);
    await page
        .getByRole("textbox", {name: "Inhalt", exact: true})
        .fill("Wie helfen Dateirechte im Unterricht?");
    await page
        .locator(".knowledge-write")
        .getByRole("button", {name: "Diskussion starten", exact: true})
        .click();
    await expect(
        page.getByRole("heading", {name: title, exact: true}),
    ).toBeVisible();
    const id = new URL(page.url()).searchParams.get("thread");
    const context = await browser.newContext({
        baseURL: process.env.E2E_BASE_URL!,
        viewport: testInfo.project.use.viewport,
        isMobile: testInfo.project.use.isMobile,
        hasTouch: testInfo.project.use.hasTouch,
    });
    const moderatorContext = await browser.newContext({
        baseURL: process.env.E2E_BASE_URL!,
        viewport: testInfo.project.use.viewport,
        isMobile: testInfo.project.use.isMobile,
        hasTouch: testInfo.project.use.hasTouch,
    });
    try {
        const responder = await context.newPage();
        await login(responder, replier);
        await responder.goto(`/forum?thread=${id}`);
        const answer = `Berechtigungen mit ls -l prüfen ${randomUUID().slice(0, 8)}`;
        await responder
            .getByRole("textbox", {name: "Antwort schreiben", exact: true})
            .fill(answer);
        await responder
            .getByRole("button", {name: "Antwort veröffentlichen", exact: true})
            .click();
        await expect(
            responder.locator(".forum-post").getByText(answer, {exact: true}),
        ).toBeVisible();
        await page.reload();
        const answerPost = page.locator(".forum-post").filter({hasText: answer});
        await answerPost
            .getByRole("button", {
                name: "Als hilfreiche Antwort markieren",
                exact: true,
            })
            .click();
        await expect(
            answerPost.getByText("Hilfreiche Antwort", {exact: true}),
        ).toBeVisible();
        // The confirmed answer is directly reachable by keyboard in both viewports.
        const jumpToAnswer = page.getByRole("button", {
            name: "Zur hilfreichen Antwort",
            exact: true,
        });
        await jumpToAnswer.press("Enter");
        await expect(answerPost).toBeFocused();
        await answerPost
            .getByRole("button", {name: "Beitrag melden", exact: true})
            .click();
        await page
            .getByLabel("Grund der Meldung", {exact: true})
            .fill("Fiktive Testmeldung zur Moderationsprüfung.");
        await page
            .getByRole("button", {name: "Meldung senden", exact: true})
            .click();
        await expect(
            page.getByText("Deine Meldung wurde übermittelt.", {exact: true}),
        ).toBeVisible();
        await responder
            .getByRole("button", {name: "Thema abonnieren", exact: true})
            .click();
        await expect(
            responder.getByRole("button", {
                name: "Abonnement beenden",
                exact: true,
            }),
        ).toBeVisible();
        await responder
            .getByRole("button", {name: "Abonnement beenden", exact: true})
            .click();
        await expect(
            responder.getByRole("button", {name: "Thema abonnieren", exact: true}),
        ).toBeVisible();
        const moderator = await moderatorContext.newPage();
        await login(moderator, admin);
        await moderator.goto(`/forum?thread=${id}`);
        await moderator
            .getByRole("button", {name: "Thema moderieren", exact: true})
            .click();
        await moderator
            .getByRole("button", {name: "Thema schließen", exact: true})
            .click();
        await moderator
            .getByRole("dialog")
            .getByRole("button", {name: "Schließen", exact: true})
            .click();
        await responder.reload();
        await expect(
            responder.getByText(
                "Dieses Thema ist geschlossen. Neue Antworten sind derzeit nicht möglich.",
                {exact: true},
            ),
        ).toBeVisible();
        await expect(
            responder.getByRole("button", {
                name: "Antwort veröffentlichen",
                exact: true,
            }),
        ).toHaveCount(0);
        await moderator
            .getByRole("button", {name: "Meldungen prüfen", exact: true})
            .click();
        const report = moderator
            .locator(".forum-reports-list>li")
            .filter({hasText: "Fiktive Testmeldung zur Moderationsprüfung."})
            .filter({has: moderator.getByText(owner.name, {exact: true})});
        await report
            .getByRole("button", {name: "Als bearbeitet markieren", exact: true})
            .click();
        await expect(report.getByText("Bearbeitet", {exact: true})).toBeVisible();
        await moderator
            .getByRole("dialog")
            .getByRole("button", {name: "Schließen", exact: true})
            .click();
        await a11y(responder);
        await responder.screenshot({
            path: `.local/screenshots/${testInfo.project.name}-forum.png`,
            fullPage: true,
        });
    } finally {
        await context.close();
        await moderatorContext.close();
    }
});
