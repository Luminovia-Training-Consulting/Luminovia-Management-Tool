/**
 * Shared password-only account fixtures and visible browser sign-in actions.
 * API clients are restricted to the canonical local random test project; callers own fixture cleanup.
 */
import {expect, type Page} from "@playwright/test";
import {execFileSync} from "node:child_process";
import {createClient} from "@supabase/supabase-js";
import {randomUUID} from "node:crypto";
import {readFileSync} from "node:fs";

/** Requires the canonical local random test project before creating a client with the supplied privileges. */
export function api(key: string) {
    if (process.env.PORTAL_TEST_MODE !== "1")
        throw new Error("Only isolated account fixtures");
    const config = readFileSync("supabase/config.toml", "utf8");
    if (!/^project_id\s*=\s*"luminovia-portal-test-[a-f0-9]+"/m.test(config))
        throw new Error("Only the canonical disposable project is permitted");
    const url = process.env.SUPABASE_URL!;
    if (!["127.0.0.1", "localhost", "[::1]"].includes(new URL(url).hostname))
        throw new Error("Only loopback profile fixtures");
    return createClient(url, key, {
        auth: {persistSession: false, autoRefreshToken: false},
    });
}

/** SDK success/error unions must be inferred together, including nullable data. */
type SdkResponse = { data: unknown; error: unknown };

/** Require non-null data only for reads/Auth operations that promise a value. */
export function checked<Response extends SdkResponse>(
    request: PromiseLike<Response>,
    options: { requireData: true },
): Promise<NonNullable<Response["data"]>>;
/** Successful PostgREST writes may legitimately return null with no error. */
export function checked<Response extends SdkResponse>(
    request: PromiseLike<Response>,
): Promise<Response["data"]>;
/** Bound failure text to the fixture contract; never print SDK/token responses. */
export async function checked<Response extends SdkResponse>(
    request: PromiseLike<Response>,
    options?: { requireData: true },
): Promise<Response["data"]> {
    let result: Response;
    try {
        result = await request;
    } catch {
        throw new Error("Fictional fixture request was not confirmed");
    }
    if (result.error !== null)
        throw new Error("Fictional fixture request was not confirmed");
    if (options?.requireData && result.data == null)
        throw new Error("Fictional fixture response data was not confirmed");
    return result.data;
}

/** Confirms native Auth uses password-only AAL1 and reports no enrolled factors. */
export async function assertPasswordOnly(client: ReturnType<typeof api>) {
    const assurance = await checked(
        client.auth.mfa.getAuthenticatorAssuranceLevel(),
        {requireData: true},
    );
    expect(assurance.currentLevel).toBe("aal1");
    const factors = await checked(client.auth.mfa.listFactors(), {
        requireData: true,
    });
    expect(factors).toEqual({
        all: [],
        totp: [],
        phone: [],
        webauthn: [],
        recovery_code: [],
    });
}

/** Creates a fictional Auth identity, profile and fixture role; the calling test owns cleanup. */
export async function actor(name: string, role: string) {
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const email = `people-ui-${randomUUID()}@example.invalid`;
    const data = await checked(
        service.auth.admin.createUser({
            email,
            password: process.env.E2E_PASSWORD!,
            email_confirm: true,
        }),
        {requireData: true},
    );
    if (!data.user) throw new Error("Fictional Auth identity was not confirmed");
    const id = data.user.id;
    await checked(
        service.from("profiles").update({display_name: name, locale: "de"}).eq("id", id),
    );
    await checked(service.from("user_roles").insert({user_id: id, role}));
    return {id, email, name};
}

/** Adds fictional clean CV metadata and an active agreement for booking workflow fixtures. */
export async function seedLecturerBookingRequirements(
    lecturerId: string,
    {contract = true}: {contract?: boolean} = {},
) {
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const documents = await checked(service.from("documents").select("id")
        .eq("owner_id", lecturerId).eq("kind", "cv").eq("status", "clean").is("deleted_at", null).limit(1));
    const contracts = await checked(service.from("contracts").select("id")
        .eq("user_id", lecturerId).eq("status", "active").limit(1));
    if (documents?.length && (!contract || contracts?.length)) return;
    const documentId = randomUUID();
    const versionId = randomUUID();
    const clientId = randomUUID();
    if (!documents?.length) await checked(service.from("documents").insert({
        id: documentId,
        owner_id: lecturerId,
        uploaded_by: lecturerId,
        scope: "personal",
        kind: "cv",
        original_name: "Fictional booking-ready lecturer CV.pdf",
        mime_type: "application/pdf",
        size_bytes: 1,
        status: "clean",
        client_id: clientId,
    }));
    if (!documents?.length) await checked(service.from("document_versions").insert({
        id: versionId,
        document_id: documentId,
        uploaded_by: lecturerId,
        client_id: clientId,
        version: 1,
        object_path: `test-fixtures/cv/${versionId}.pdf`,
        original_name: "Fictional booking-ready lecturer CV.pdf",
        mime_type: "application/pdf",
        size_bytes: 1,
        sha256: "a".repeat(64),
        scanner_version: "isolated-e2e-fixture",
        status: "clean",
    }));
    if (!documents?.length) await checked(service.from("documents").update({current_version_id: versionId}).eq("id", documentId));
    if (contract && !contracts?.length) await checked(service.from("contracts").insert({
        user_id: lecturerId,
        status: "active",
        effective_from: "2000-01-01T00:00:00Z",
        expires_at: "2100-01-01T00:00:00Z",
        version: 1,
    }));
}

/** Creates a fictional lecturer whose scanned CV and active agreement satisfy job booking gates. */
export async function bookableLecturer(name: string) {
    const lecturer = await actor(name, "lecturer");
    await seedLecturerBookingRequirements(lecturer.id);
    return lecturer;
}

/** Seeds a format-validated company agreement for internal company-only booking tests. */
export function seedCompanyBookingRequirements(ownerId: string, organisationId: string) {
    const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
    if (process.env.PORTAL_TEST_MODE !== "1" || !uuid.test(ownerId) || !uuid.test(organisationId))
        throw new Error("Company booking fixtures require canonical fictional IDs");
    const project = /^project_id\s*=\s*"(luminovia-portal-test-[a-f0-9]+)"/m.exec(
        readFileSync("supabase/config.toml", "utf8"),
    )?.[1];
    if (!project) throw new Error("Company booking fixtures require the disposable test project");
    const container = process.env.PORTAL_DB_CONTAINER ?? `supabase_db_${project}`;
    if (container !== `supabase_db_${project}`)
        throw new Error("Company booking fixtures refuse an unrelated database container");
    const documentId = randomUUID();
    const versionId = randomUUID();
    const clientId = randomUUID();
    const digest = "a".repeat(64);
    const sql = `begin;
insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
values('${documentId}','${ownerId}','${ownerId}','personal','organisation_contract','Fictional company agreement.pdf','application/pdf',1,'clean','${clientId}');
insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)
values('${versionId}','${documentId}','${ownerId}','${clientId}',1,'${ownerId}/${versionId}','Fictional company agreement.pdf','application/pdf',1,'clean','${digest}','Luminovia file format validation v1');
update public.documents set current_version_id='${versionId}' where id='${documentId}';
insert into private.organisation_contract_files(document_id,version_id,organisation_id,expected_sha256,retained_at)
values('${documentId}','${versionId}','${organisationId}','${digest}',clock_timestamp());
commit;`;
    execFileSync("docker", [
        "exec", "-i", container, "psql", "-U", "postgres", "-d", "postgres",
        "-X", "-q", "-v", "ON_ERROR_STOP=1",
    ], {input: sql, stdio: ["pipe", "pipe", "pipe"], timeout: 20_000});
}

/** Signs this test actor in through the visible form and waits for confirmed navigation. */
export async function login(page: Page, email: string, landing = /\/$/) {
    const identifier = page.getByLabel(/^(E-Mail|Email)$/, {exact: true});
    await page.addInitScript(() => {
        if (localStorage.getItem("luminovia.language") === null) {
            localStorage.setItem("luminovia.language", "de");
        }
    });
    // Retry the development page if its form never mounts. Submit credentials
    // only once after the visible login form is ready.
    await expect(async () => {
        await page.goto("/login", {waitUntil: "commit", timeout: 8_000});
        await expect(identifier).toBeVisible({timeout: 8_000});
    }).toPass({timeout: 28_000, intervals: [300]});
    await identifier.fill(email);
    await page
        .getByLabel(/^(Passwort|Password)$/, {exact: true})
        .fill(process.env.E2E_PASSWORD!);
    await page
        .getByRole("button", {name: /^(Anmelden|Sign in)$/, exact: true})
        .click();
    await expect(page).toHaveURL(landing);
}

/** Signs in through the visible password form; server permissions authorize management workflows. */
export async function adminLogin(page: Page, user: { email: string }) {
    await login(page, user.email);
}

export async function signOut(page: Page) {
    const mobileMenu = page.locator(".mobile-more > summary");
    const button = {name: /^(Abmelden|Sign out)$/};
    if (await mobileMenu.isVisible()) {
        const disclosure = page.locator(".mobile-more");
        if (!(await disclosure.evaluate((menu) => menu.hasAttribute("open"))))
            await mobileMenu.click();
        await disclosure.getByRole("button", button).click();
    } else {
        await page.locator(".sidebar").getByRole("button", button).click();
    }
}
