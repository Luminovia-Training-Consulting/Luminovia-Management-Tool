/**
 * Real Auth/HTTP checks for tenant permissions and separate gross, platform and net shares.
 * Separate fictional identities verify actual API results and denied access; responses are not browser mocks.
 */
import assert from "node:assert/strict";
import {randomUUID} from "node:crypto";
import {execFileSync} from "node:child_process";
import {readFileSync} from "node:fs";
import {createClient} from "@supabase/supabase-js";
import {assertPasswordOnly} from "./testing/password-only.mjs";
import {accountingTestPdf} from "./testing/accounting-pdf.mjs";
import {testActorHeaders} from "./testing/api.mjs";

if (process.env.PORTAL_TEST_MODE !== "1")
    throw new Error("Commission API mutations require isolated ./portal test.");
process.loadEnvFile(".env.test.local");
const url = process.env.SUPABASE_URL;
assert.ok(
    url && ["127.0.0.1", "localhost", "[::1]"].includes(new URL(url).hostname),
    "Commission tests only permit loopback projects.",
);
const project = /^project_id\s*=\s*"([a-zA-Z0-9_-]+)"/m.exec(
    readFileSync("supabase/config.toml", "utf8"),
)?.[1];
assert.ok(
    project?.startsWith("luminovia-portal-test-"),
    "Only an isolated test project is permitted.",
);
const container = process.env.PORTAL_DB_CONTAINER ?? `supabase_db_${project}`;
assert.equal(
    container,
    `supabase_db_${project}`,
    "Test database must belong to this isolated project.",
);
const origin = new URL(
    process.env.PORTAL_APP_ORIGIN ??
    process.env.E2E_BASE_URL ??
    "http://127.0.0.1:5273",
).origin;
/** Creates a separate SDK client without persistent sessions or automatic session refresh. */
const make = (key) =>
    createClient(url, key, {
        auth: {persistSession: false, autoRefreshToken: false},
    });
const service = make(process.env.SUPABASE_SERVICE_ROLE_KEY),
    users = [],
    clients = [],
    jobs = [],
    orgs = [];
const suffix = randomUUID();

/** Requires actual SDK success before returning the response data. */
async function checked(request, label) {
    const {data, error} = await request;
    assert.equal(error, null, `${label}: ${error?.message}`);
    return data;
}

/** Creates separate fictional accounts and signs them in through Auth; their IDs belong only to the fixture. */
async function fixture(name, role) {
    const email = `commission-${name}-${suffix}@example.invalid`;
    const auth = await checked(
        service.auth.admin.createUser({
            email,
            password: process.env.E2E_PASSWORD,
            email_confirm: true,
        }),
        "Create fictional commission actor",
    );
    users.push(auth.user.id);
    await checked(
        service.from("user_roles").insert({user_id: auth.user.id, role}),
        "Assign fixture role",
    );
    await checked(
        service
            .from("profiles")
            .update({display_name: `Fictional ${name}`})
            .eq("id", auth.user.id),
        "Name fictional actor",
    );
    const client = make(process.env.SUPABASE_ANON_KEY);
    clients.push(client);
    await checked(
        client.auth.signInWithPassword({
            email,
            password: process.env.E2E_PASSWORD,
        }),
        "Real Auth sign-in",
    );
    return {client, id: auth.user.id};
}

/** Confirms privileged requests work with password-only AAL1 and no enrolled factors. */
async function passwordOnly(actor) {
    await assertPasswordOnly(actor.client);
}

/** Adds disposable clean-CV and active-agreement metadata for a lecturer claim fixture. */
async function seedTakeoverPrerequisites(actor) {
    const documentId = randomUUID(),
        versionId = randomUUID(),
        clientId = randomUUID();
    await checked(
        service.from("documents").insert({
            id: documentId,
            owner_id: actor.id,
            uploaded_by: actor.id,
            scope: "personal",
            kind: "cv",
            original_name: "Fictional commission lecturer CV.pdf",
            mime_type: "application/pdf",
            size_bytes: 1,
            status: "clean",
            client_id: clientId,
        }),
        "Create clean CV for commissioned lecturer fixture",
    );
    await checked(
        service.from("document_versions").insert({
            id: versionId,
            document_id: documentId,
            uploaded_by: actor.id,
            client_id: clientId,
            version: 1,
            object_path: `commission-fixtures/cv/${versionId}.pdf`,
            original_name: "Fictional commission lecturer CV.pdf",
            mime_type: "application/pdf",
            size_bytes: 1,
            sha256: "b".repeat(64),
            scanner_version: "isolated-api-fixture",
            status: "clean",
        }),
        "Create clean CV version for commissioned lecturer fixture",
    );
    await checked(
        service.from("documents").update({current_version_id: versionId}).eq("id", documentId),
        "Set commissioned lecturer CV current version",
    );
    await checked(
        service.from("contracts").insert({
            user_id: actor.id,
            status: "active",
            effective_from: "2000-01-01T00:00:00Z",
            expires_at: "2100-01-01T00:00:00Z",
            version: 1,
            title: "Fictional commission test agreement",
        }),
        "Create active commissioned lecturer agreement",
    );
}

/** Creates this module's fictional inputs; authoritative validation remains on the server. */
const payload = (day = 0, gross = 100.01, currency = "EUR") => ({
    title: `Fictional commissioned course ${suffix} ${day}`,
    description: "Auth API test",
    delivery_type: "online",
    location: "",
    time_zone: "Europe/Berlin",
    gross_amount: gross,
    gross_total_amount: gross,
    currency,
    rate_unit: "fixed_total",
    sessions: [
        {
            starts_at: new Date(Date.now() + (95 + day) * 86400000).toISOString(),
            ends_at: new Date(
                Date.now() + (95 + day) * 86400000 + 3600000,
            ).toISOString(),
        },
    ],
    topic_ids: [],
});

/** Sends real fixture bytes through the authenticated file endpoint; format validation and release remain server responsibilities. */
async function upload(actor, bytes, kind, owner, replace, expectedStatus = 200) {
    const form = new FormData();
    form.set(
        "file",
        new File([bytes], `${kind}.pdf`, {type: "application/pdf"}),
    );
    form.set("scope", "personal");
    form.set("kind", kind);
    form.set("client_id", randomUUID());
    if (owner) form.set("owner_id", owner);
    if (replace) form.set("replace_id", replace);
    const response = await fetch(`${url}/functions/v1/files`, {
        method: "POST",
        headers: await testActorHeaders(actor, origin),
        body: form,
        signal: AbortSignal.timeout(90000),
    });
    const body = await response.json();
    assert.equal(
        response.status,
        expectedStatus,
        `Actual format-validated ${kind} upload: ${body.error ?? "unexpected response"}`,
    );
    if (expectedStatus !== 200) return;
    assert.equal(body.document.status, "clean");
    return body.document;
}

try {
    const admin = await fixture("admin", "admin"),
        peerAdmin = await fixture("peer-admin", "admin"),
        management = await fixture("management", "management"),
        client = await fixture("clientA", "client"),
        other = await fixture("clientB", "client"),
        participant = await fixture("participant", "participant"),
        lecturer = await fixture("lecturer", "lecturer"),
        senior = await fixture("senior", "senior_lecturer");
    const administratorCommissionReport = await checked(
        admin.client.rpc("commission_report"),
        "Finance-permission administrator reads gross with current password-only policy",
    );
    assert.ok(Array.isArray(administratorCommissionReport));
    await passwordOnly(admin);
    await passwordOnly(peerAdmin);
    await passwordOnly(management);
    await checked(
        admin.client.rpc("save_lecturer_compensation", {
            p_user_id: lecturer.id,
            p_mode: "percent",
            p_percent: 31,
            p_daily_rate: 200,
            p_currency: "EUR",
            p_expected_version: 1,
        }),
        "Set fictional regular lecturer quote",
    );
    await checked(
        admin.client.rpc("save_lecturer_compensation", {
            p_user_id: senior.id,
            p_mode: "percent",
            p_percent: 73,
            p_daily_rate: 200,
            p_currency: "EUR",
            p_expected_version: 1,
        }),
        "Set fictional senior lecturer quote",
    );
    const lecturerOverride = await checked(
            admin.client.rpc("lecturer_compensation", {p_user_id: lecturer.id}),
            "Read current fictional lecturer override",
        ),
        seniorOverride = await checked(
            admin.client.rpc("lecturer_compensation", {p_user_id: senior.id}),
            "Read current fictional senior lecturer override",
        );
    assert.equal(lecturerOverride.percent, 31);
    assert.equal(lecturerOverride.is_customized, true);
    assert.equal(seniorOverride.percent, 73);
    assert.equal(seniorOverride.is_customized, true);
    for (const who of [management, lecturer, senior])
        assert.ok(
            (await who.client.rpc("commission_report")).error,
            "Management/lecturer cannot read gross even with password-only authentication",
        );
    const org = await checked(
        admin.client.rpc("save_organisation", {
            p_id: null,
            p_payload: {
                name: `Fictional commission customer A ${suffix}`,
                country: "DE",
                time_zone: "Europe/Berlin",
            },
        }),
        "Create real customer A",
    );
    orgs.push(org);
    const otherOrg = await checked(
        peerAdmin.client.rpc("save_organisation", {
            p_id: null,
            p_payload: {
                name: `Fictional commission customer B ${suffix}`,
                country: "AU",
                time_zone: "Australia/Brisbane",
            },
        }),
        "Create real customer B",
    );
    orgs.push(otherOrg);
    await checked(
        admin.client.rpc("manage_client_organisation", {
            p_user_id: client.id,
            p_organisation_id: org,
        }),
        "Link actual client A",
    );
    await checked(
        peerAdmin.client.rpc("manage_client_organisation", {
            p_user_id: other.id,
            p_organisation_id: otherOrg,
        }),
        "Link actual client B",
    );
    assert.deepEqual(
        (
            await checked(
                client.client.rpc("client_organisations"),
                "Own client organisations",
            )
        ).map((o) => o.id),
        [org],
    );
    assert.ok(
        (
            await client.client.rpc("manage_client_organisation", {
                p_user_id: client.id,
                p_organisation_id: otherOrg,
            })
        ).error,
    );
    assert.ok(
        (
            await client.client.rpc("create_client_request", {
                p_organisation_id: otherOrg,
                p_payload: payload(),
                p_client_id: randomUUID(),
            })
        ).error,
        "Cross-org request denied",
    );
    // A client may cancel an unpublished request only within its own organisation.
    // Retrying the committed cancellation must preserve one audit record and never create an offer.
    const cancellation = await checked(
        client.client.rpc("create_client_request", {
            p_organisation_id: org,
            p_payload: payload(7),
            p_client_id: randomUUID(),
        }),
        "Create request for real cancellation workflow",
    );
    assert.equal(
        (
            await other.client.rpc("cancel_client_request", {
                p_request_id: cancellation,
            })
        ).error?.code,
        "42501",
        "Other client cannot cancel cross-organisation request",
    );
    assert.equal(
        (
            await lecturer.client.rpc("cancel_client_request", {
                p_request_id: cancellation,
            })
        ).error?.code,
        "42501",
        "Lecturer cannot cancel a client request",
    );
    assert.equal(
        (
            await checked(
                client.client.rpc("client_requests"),
                "Rejected cancellation preserves submitted request",
            )
        ).find((r) => r.id === cancellation).status,
        "submitted",
    );
    await checked(
        client.client.rpc("cancel_client_request", {p_request_id: cancellation}),
        "Client cancels own unsubmitted-to-market request",
    );
    await checked(
        client.client.rpc("cancel_client_request", {p_request_id: cancellation}),
        "Cancelled request retry is idempotent",
    );
    const cancelled = (
        await checked(
            client.client.rpc("client_requests"),
            "Read cancelled request",
        )
    ).find((r) => r.id === cancellation);
    assert.equal(cancelled.status, "cancelled");
    assert.equal(cancelled.job_id, null);
    assert.equal(
        (
            await admin.client.rpc("publish_client_request", {
                p_request_id: cancellation,
                p_requires_contract: false,
            })
        ).error?.code,
        "22023",
        "Cancelled request cannot be published",
    );
    const cancelAudit = await checked(
        service
            .from("audit_events")
            .select("id")
            .eq("action", "client.request_cancelled")
            .eq("resource_id", cancellation),
        "Read actual cancellation audit",
    );
    assert.equal(
        cancelAudit.length,
        1,
        "Retry preserves a single cancellation audit",
    );
    const requestKey = randomUUID(),
        requestArgs = {
            p_organisation_id: org,
            p_payload: payload(),
            p_client_id: requestKey,
        };
    const request = await checked(
        client.client.rpc("create_client_request", requestArgs),
        "Create real scoped gross request",
    );
    assert.equal(
        await checked(
            client.client.rpc("create_client_request", requestArgs),
            "Retry scoped request",
        ),
        request,
    );
    assert.deepEqual(
        await checked(
            other.client.rpc("client_requests", {p_organisation_id: org}),
            "Other client request isolation",
        ),
        [],
    );
    assert.ok(
        (
            await client.client.rpc("publish_client_request", {
                p_request_id: request,
                p_requires_contract: false,
            })
        ).error,
        "Client cannot set lecturer offer/commission",
    );
    const defaultPolicy = await checked(
        admin.client.rpc("commission_access"),
        "Read the configured default offer policy before publication",
    );
    const job = await checked(
        admin.client.rpc("publish_client_request", {
            p_request_id: request,
            p_requires_contract: false,
            p_terms: "Immutable actual API net fee",
        }),
        "Publish request with private fictional test policy",
    );
    jobs.push(job);
    // Once published, only the separate audited job lifecycle may change accepted availability.
    assert.equal(
        (
            await client.client.rpc("cancel_client_request", {
                p_request_id: request,
            })
        ).error?.code,
        "22023",
        "A published request must use audited job cancellation, not erase the published offer",
    );
    assert.equal(
        (
            await checked(
                client.client.rpc("client_requests"),
                "Rejected cancellation preserves published request",
            )
        ).find((r) => r.id === request).job_id,
        job,
    );
    const offer = (
        await checked(lecturer.client.rpc("job_offers"), "Read sanitized lecturer offers")
    ).find((item) => item.id === job);
    assert.ok(offer, "Published offer remains available through the scoped lecturer API");
    assert.equal(offer.customer_name, "", "Customer identity stays hidden before its reveal window");
    assert.equal("course_run_id" in offer, false, "Hidden customer linkage is omitted from the REST projection");
    const expectedCommissionNet = Math.round(
        100.01 * (defaultPolicy.regular_lecturer_percent ?? 50),
    ) / 100;
    assert.equal(Number(offer.amount), expectedCommissionNet);
    assert.equal(Number(offer.total_amount), expectedCommissionNet);
    assert.ok(
        !Object.keys(offer).some((k) => /gross|platform|commission/.test(k)),
    );
    const adminPolicy = await checked(
        admin.client.rpc("commission_offer_policy", {p_job_id: job}),
        "Captured administrative offer policy",
    );
    assert.deepEqual(adminPolicy, {
        regular_lecturer_percent: defaultPolicy.regular_lecturer_percent ?? 50,
        senior_lecturer_percent: defaultPolicy.senior_lecturer_percent ?? 50,
        policy_version: defaultPolicy.policy_version || 1,
    });
    for (const who of [management, lecturer, senior, client, other]) {
        const privateAccess = await checked(
            who.client.rpc("commission_access"),
            "Bounded policy access",
        );
        assert.equal("regular_lecturer_percent" in privateAccess, false);
        assert.equal("senior_lecturer_percent" in privateAccess, false);
        assert.equal(
            (await who.client.rpc("commission_offer_policy", {p_job_id: job})).error
                ?.code,
            "42501",
        );
        assert.equal(
            (
                await who.client.rpc("configure_compensation_policy", {
                    p_regular_percent: 32,
                    p_senior_percent: 74,
                    p_expected_version: adminPolicy.policy_version,
                })
            ).error?.code,
            "42501",
        );
    }
    assert.ok(
        (
            await lecturer.client
                .schema("private")
                .from("job_commission_offers")
                .select("*")
        ).error,
        "Private schema cannot be queried through REST",
    );
    assert.ok(
        (await lecturer.client.from("job_commission_offers").select("*")).error,
        "No public gross mirror",
    );
    await checked(
        lecturer.client.auth.updateUser({
            data: {roles: ["owner"], role: "owner"},
        }),
        "Forge editable metadata",
    );
    assert.equal(
        (
            await checked(
                lecturer.client.rpc("commission_access"),
                "Metadata ignored",
            )
        ).can_manage_gross,
        false,
    );
    await Promise.all([seedTakeoverPrerequisites(lecturer), seedTakeoverPrerequisites(senior)]);
    const teacherQuote = (
            await checked(lecturer.client.rpc("job_offers"), "Own teacher quote")
        ).find((row) => row.id === job),
        seniorQuote = (
            await checked(senior.client.rpc("job_offers"), "Own senior quote")
        ).find((row) => row.id === job);
    assert.equal(Number(teacherQuote.total_amount), 31);
    assert.equal(Number(seniorQuote.total_amount), 73.01);
    const calls = Array.from({length: 10}, (_, index) =>
        (index % 2 ? lecturer : senior).client.rpc("claim_job", {
            p_job_id: job,
            p_idempotency_key: randomUUID(),
            p_terms_version:
                index % 2 ? teacherQuote.terms_version : seniorQuote.terms_version,
        }),
    );
    const results = await Promise.all(
        calls.map((call) => checked(call, "Actual concurrent commissioned claim")),
    );
    assert.equal(results.filter((r) => r.status === "confirmed").length, 1);
    assert.equal(results.filter((r) => r.status === "filled").length, 9);
    const winningIndex = results.findIndex((r) => r.status === "confirmed"),
        winner = winningIndex % 2 ? lecturer : senior,
        claim = results[winningIndex].claim_id;
    const expectedNet = winner === senior ? 73.01 : 31;
    const accepted = await checked(
        winner.client.from("job_claims").select("*").eq("id", claim).single(),
        "Own accepted net snapshot",
    );
    assert.equal(Number(accepted.total_amount), expectedNet);
    assert.ok(
        !Object.keys(accepted).some((k) => /gross|platform|commission/.test(k)),
    );
    const report = (
        await checked(
            peerAdmin.client.rpc("commission_report"),
            "Actual private administrative revenue",
        )
    ).find((row) => row.job_id === job);
    assert.equal(report.pricing_model, "commission");
    assert.equal(Number(report.gross_total_amount), 100.01);
    assert.equal(
        Number(report.platform_total_amount),
        Number((100.01 - expectedNet).toFixed(2)),
    );
    assert.equal(Number(report.lecturer_net_total_amount), expectedNet);
    assert.equal(report.claim_id, claim);
    // Omit the forbidden per-offer percentage so this reaches the accepted-history guard.
    // A rejection must leave both the lecturer's deal and the private revenue snapshot exact.
    const refusedReprice = await admin.client.rpc("set_job_commission", {
        p_job_id: job,
        p_gross_amount: 200,
        p_gross_total_amount: 200,
    });
    assert.equal(refusedReprice.error?.code, "22023");
    assert.equal(
        refusedReprice.error?.message,
        "Only unaccepted offers can change commission",
        "Accepted history itself must prevent repricing",
    );
    assert.equal(refusedReprice.data, null);
    assert.deepEqual(
        await checked(
            winner.client.from("job_claims").select("*").eq("id", claim).single(),
            "Re-read exact accepted deal after rejected repricing",
        ),
        accepted,
        "Rejected repricing preserves every accepted snapshot field",
    );
    assert.deepEqual(
        (
            await checked(
                peerAdmin.client.rpc("commission_report"),
                "Re-read private revenue after rejected repricing",
            )
        ).find((row) => row.job_id === job),
        report,
        "Rejected repricing preserves the exact private revenue projection",
    );
    const statement = await checked(
        client.client.rpc("client_spend_summary"),
        "Actual client spend",
    );
    assert.ok(statement.every((row) => row.organisation_id === org));
    assert.equal(
        Number(
            statement.find((row) => row.currency === "EUR").gross_assigned_amount,
        ),
        100.01,
    );
    assert.ok(statement[0].teachers.some((p) => p.id === winner.id));
    assert.deepEqual(
        await checked(
            other.client.rpc("client_spend_summary"),
            "Other client has no spending",
        ),
        [],
    );
    const invoiceDoc = await upload(
        winner,
        accountingTestPdf("Fictional net-fee invoice - QA only."),
        "invoice",
    );
    const issued = new Date().toISOString().slice(0, 10),
        due = new Date(Date.now() + 86400000).toISOString().slice(0, 10);
    const invoiceArgs = {
        p_number: `NET-${suffix}`,
        p_claim_ids: [claim],
        p_document_version_id: invoiceDoc.current_version_id,
        p_issued_on: issued,
        p_due_on: due,
        p_client_id: randomUUID(),
    };
    const earlyInvoice = await winner.client.rpc("submit_invoice", invoiceArgs);
    assert.equal(earlyInvoice.error?.code, "22023");
    assert.match(earlyInvoice.error?.message ?? "", /invoice_not_ready/);
    const elapsed = {
        starts_at: new Date(Date.now() - 12 * 3600000).toISOString(),
        ends_at: new Date(Date.now() - 11 * 3600000).toISOString(),
    };
    await checked(
        service.from("job_sessions").update(elapsed).eq("job_id", job)
            .select("id").single(),
        "Move the exact fictional commissioned session into the past",
    );
    await checked(
        service.from("assignment_sessions").update(elapsed).eq("claim_id", claim)
            .eq("lecturer_id", winner.id).select("id").single(),
        "Move the exact winning allocation into the past",
    );
    assert.deepEqual(
        await checked(
            winner.client.from("job_claims").select("*").eq("id", claim).single(),
            "Verify session completion preserves the exact accepted deal",
        ),
        accepted,
    );
    const invoice = await checked(
        winner.client.rpc("submit_invoice", invoiceArgs),
        "Invoice uses net compensation",
    );
    let record = (
        await checked(winner.client.rpc("invoice_records"), "Own net invoice")
    ).find((row) => row.id === invoice);
    assert.equal(Number(record.total_amount), expectedNet);
    await checked(
        winner.client.rpc("set_invoice_labels", {
            p_invoice_id: invoice,
            p_labels: [" Teaching ", "Teaching", "Reviewed"],
        }),
        "Owner invoice labels",
    );
    record = (
        await checked(winner.client.rpc("invoice_records"), "Read invoice labels")
    ).find((row) => row.id === invoice);
    assert.deepEqual(record.labels, ["Reviewed", "Teaching"]);
    assert.equal(Number(record.total_amount), expectedNet);
    assert.ok(
        (
            await client.client.rpc("set_invoice_labels", {
                p_invoice_id: invoice,
                p_labels: ["Forged"],
            })
        ).error,
    );
    await checked(
        management.client.rpc("set_invoice_labels", {
            p_invoice_id: invoice,
            p_labels: ["Finance QA"],
        }),
        "password-only authentication finance operations can organize net invoice",
    );
    assert.ok(
        (await management.client.rpc("commission_report")).error,
        "Invoice operations do not grant gross",
    );
    const peerAdminBody = {
        ...payload(2, 200, "AUD"),
        terms: "Second administrator’s accepted net",
        requires_contract: false,
    };
    const ownJob = await checked(
        peerAdmin.client.rpc("create_commission_job", {
            p_organisation_id: org,
            p_payload: peerAdminBody,
            p_client_id: randomUUID(),
        }),
        "Create a second administrator’s AUD commissioned offer",
    );
    jobs.push(ownJob);
    const claimOffer = (actor, jobId, termsVersion) =>
        actor.client.rpc("claim_job", {
            p_job_id: jobId,
            p_idempotency_key: randomUUID(),
            p_terms_version: termsVersion,
        });
    const roleBoundaryPdf = accountingTestPdf("Fictional role boundary invoice");
    for (const [role, actor] of [
        ["management", management],
        ["client", client],
    ]) {
        const access = await checked(
            actor.client.rpc("commercial_access"),
            `${role}-only invoice permission`,
        );
        assert.equal(access.can_submit_invoice, false, role);
        const claim = await checked(
            claimOffer(actor, ownJob, 1),
            `${role}-only claim eligibility`,
        );
        assert.equal(claim.status, "not_eligible", role);
        await upload(actor, roleBoundaryPdf, "invoice", null, null, 403);
    }
    assert.equal((await claimOffer(participant, ownJob, 1)).error?.code, "42501");
    await upload(participant, roleBoundaryPdf, "invoice", null, null, 403);
    const adminJob = await checked(
        admin.client.rpc("create_commission_job", {
            p_organisation_id: org,
            p_payload: {
                ...payload(3, 200),
                terms: "Administrator own accepted net",
                requires_contract: false,
            },
            p_client_id: randomUUID(),
        }),
        "Create a separate commissioned offer for administrator self-claim",
    );
    jobs.push(adminJob);
    const adminOffer = (
        await checked(admin.client.rpc("job_offers"), "Administrator marketplace quote")
    ).find((row) => row.id === adminJob);
    assert.ok(adminOffer, "Administrator can see the eligible offer");
    assert.equal(
        (
            await checked(
                claimOffer(admin, adminJob, adminOffer.terms_version + 1),
                "Administrator still needs consent to the current offer terms",
            )
        ).status,
        "terms_changed",
    );
    const adminClaim = await checked(
        claimOffer(admin, adminJob, adminOffer.terms_version),
        "Administrator can accept the exact current offer",
    );
    assert.equal(adminClaim.status, "confirmed");
    assert.ok(adminClaim.claim_id);
    assert.equal(
        (
            await checked(
                admin.client.rpc("commercial_access"),
                "Administrator's confirmed assignment invoice permission",
            )
        ).can_submit_invoice,
        false,
    );
    await upload(admin, roleBoundaryPdf, "invoice", null, null, 403);
    await checked(
        service.from("user_roles").insert({user_id: peerAdmin.id, role: "lecturer"}),
        "Grant the second administrator an explicit lecturer role",
    );
    await seedTakeoverPrerequisites(peerAdmin);
    const ownOffer = (
        await checked(
            peerAdmin.client.rpc("job_offers"),
            "Own functional lecturer quote",
        )
    ).find((row) => row.id === ownJob);
    assert.equal(
        (
            await checked(
                claimOffer(peerAdmin, ownJob, ownOffer.terms_version),
                "Administrator with a lecturer role claims their own offer",
            )
        ).status,
        "confirmed",
    );
    assert.equal(
        (
            await checked(
                peerAdmin.client.rpc("commercial_access"),
                "Own invoice capability",
            )
        ).can_submit_invoice,
        true,
    );
    await upload(peerAdmin, roleBoundaryPdf, "invoice");
    await checked(
        service
            .from("user_roles")
            .delete()
            .eq("user_id", peerAdmin.id)
            .eq("role", "lecturer"),
        "Revoke the active lecturer role from the second administrator",
    );
    await upload(peerAdmin, roleBoundaryPdf, "invoice", null, null, 403);
    const currencies = await checked(
        client.client.rpc("client_spend_summary"),
        "Separate original-currency spend",
    );
    assert.deepEqual(
        new Set(currencies.map((r) => r.currency)),
        new Set(["EUR", "AUD"]),
    );
    await checked(
        admin.client.rpc("manage_client_organisation", {
            p_user_id: client.id,
            p_organisation_id: org,
            p_remove: true,
        }),
        "Revoke current membership",
    );
    assert.deepEqual(
        await checked(
            client.client.rpc("client_requests"),
            "Old token loses client requests",
        ),
        [],
    );
    assert.deepEqual(
        await checked(
            client.client.rpc("client_spend_summary"),
            "Old token loses spend",
        ),
        [],
    );
    const ownEvent = await checked(
        lecturer.client
            .from("personal_events")
            .insert({
                user_id: lecturer.id,
                title: "Private commission test",
                starts_at: "2045-01-01T08:00:00Z",
                ends_at: "2045-01-01T09:00:00Z",
            })
            .select("id")
            .single(),
        "Create actual private event",
    );
    assert.deepEqual(
        await checked(
            peerAdmin.client.from("personal_events").select("id").eq("id", ownEvent.id),
            "Administrator access preserves private calendars",
        ),
        [],
    );
    console.log(
        "PASS: actual Auth/password-only authentication/REST/file format validation commission: client request cancellation/idempotent audit and published-offer safeguards, cross-org isolation and revocation, private fictional role-policy rounding, hidden gross, atomic claims/revenue, exact accepted-history repricing refusal with unchanged deal/revenue, immutable net invoice+labels, separate EUR/AUD, exact administrator self-claim with lecturer-only invoice uploads, immediate role revocation and private-calendar boundary.",
    );
} finally {
    for (const client of clients) await client.removeAllChannels();
    if (users.length) {
        // Only the exact UUID-scoped fixtures in this already isolated scratch project.
        const ids = users
            .map((id) => {
                assert.match(id, /^[0-9a-f-]{36}$/);
                return `'${id}'`;
            })
            .join(",");
        execFileSync(
            "docker",
            [
                "exec",
                "-i",
                container,
                "psql",
                "-U",
                "postgres",
                "-d",
                "postgres",
                "-X",
                "-q",
                "-v",
                "ON_ERROR_STOP=1",
            ],
            {
                input: `begin;delete from private.claim_revenue_ledger where lecturer_id in (${ids});delete from private.job_commission_offers where job_id in(select job_id from private.client_course_requests where requested_by in (${ids}));delete from private.client_course_requests where requested_by in (${ids});commit;`,
                stdio: ["pipe", "pipe", "pipe"],
            },
        );
        const invoices = await checked(
            service.from("invoices").select("id").in("user_id", users),
            "Select scoped net invoices",
        );
        if (invoices.length) {
            const ids = invoices.map((i) => i.id);
            await checked(
                service.from("payment_records").delete().in("invoice_id", ids),
                "Clean scoped payments",
            );
            await checked(
                service.from("invoice_items").delete().in("invoice_id", ids),
                "Clean scoped invoice items",
            );
            await checked(
                service.from("invoices").delete().in("id", ids),
                "Clean scoped invoices",
            );
        }
        const rooms = jobs.length
            ? await checked(
                service.from("chat_rooms").select("id").in("job_id", jobs),
                "Select scoped course rooms",
            )
            : [];
        if (rooms.length) {
            const ids = rooms.map((r) => r.id);
            await checked(
                service.from("chat_members").delete().in("room_id", ids),
                "Clean scoped members",
            );
            await checked(
                service.from("chat_rooms").delete().in("id", ids),
                "Clean scoped rooms",
            );
        }
        const claims = jobs.length
            ? await checked(
                service.from("job_claims").select("id").in("job_id", jobs),
                "Select scoped claims",
            )
            : [];
        if (claims.length) {
            const ids = claims.map((c) => c.id);
            await checked(
                service.from("claim_events").delete().in("claim_id", ids),
                "Clean scoped claim events",
            );
            await checked(
                service.from("assignment_sessions").delete().in("claim_id", ids),
                "Clean scoped allocation",
            );
            await checked(
                service.from("notifications").delete().in("resource_id", ids),
                "Clean scoped notifications",
            );
            await checked(
                service.from("job_claims").delete().in("id", ids),
                "Clean scoped claims",
            );
        }
        const jobRows = jobs.length
            ? await checked(
                service.from("jobs").select("course_run_id").in("id", jobs),
                "Select scoped runs",
            )
            : [];
        if (jobs.length)
            await checked(
                service.from("jobs").delete().in("id", jobs),
                "Clean scoped offers",
            );
        const runIds = jobRows.map((j) => j.course_run_id).filter(Boolean);
        if (runIds.length) {
            const runs = await checked(
                service.from("course_runs").select("id,template_id").in("id", runIds),
                "Read scoped templates",
            );
            await checked(
                service.from("course_sessions").delete().in("course_run_id", runIds),
                "Clean scoped sessions",
            );
            await checked(
                service.from("course_runs").delete().in("id", runIds),
                "Clean scoped runs",
            );
            const ids = runs.map((r) => r.template_id);
            await checked(
                service.from("course_template_topics").delete().in("template_id", ids),
                "Clean scoped template topics",
            );
            await checked(
                service.from("course_templates").delete().in("id", ids),
                "Clean scoped templates",
            );
        }
        await checked(
            service.from("contracts").delete().in("user_id", users),
            "Clean scoped lecturer agreements",
        );
        const docs = await checked(
            service.from("documents").select("id").in("owner_id", users),
            "Read scoped PDFs",
        );
        if (docs.length) {
            const ids = docs.map((d) => d.id),
                versions = await checked(
                    service
                        .from("document_versions")
                        .select("object_path")
                        .in("document_id", ids),
                    "Read scoped objects",
                );
            const paths = versions.map((v) => v.object_path);
            await checked(
                service.storage.from("portal-clean").remove(paths),
                "Clean scoped binary files",
            );
            await checked(
                service.storage.from("portal-quarantine").remove(paths),
                "Clean scoped quarantine",
            );
            await checked(
                service
                    .from("documents")
                    .update({current_version_id: null})
                    .in("id", ids),
                "Release scoped pointers",
            );
            await checked(
                service.from("document_versions").delete().in("document_id", ids),
                "Clean scoped versions",
            );
            await checked(
                service.from("documents").delete().in("id", ids),
                "Clean scoped metadata",
            );
        }
        await checked(
            service.from("personal_events").delete().in("user_id", users),
            "Clean scoped private event",
        );
        await checked(
            service
                .from("client_organisation_memberships")
                .delete()
                .in("user_id", users),
            "Clean scoped client memberships",
        );
        if (orgs.length)
            await checked(
                service.from("organisations").delete().in("id", orgs),
                "Clean scoped customers",
            );
        await checked(
            service.from("audit_events").delete().in("actor_id", users),
            "Clean scoped audit",
        );
        for (const id of users)
            await checked(
                service.auth.admin.deleteUser(id),
                "Remove scoped test account",
            );
    }
}
