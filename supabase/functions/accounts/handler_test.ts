/**
 * Account HTTP cases inject Auth/RPC/delivery with fictional UUIDs. Exercise methods, input, caller propagation and reservation; native Auth/RLS is checked separately.
 */
import assert from "node:assert/strict";
import {type AccountDependencies, createAccountHandler} from "./handler.ts";
import {parseCompanyParticipantInvitation, parseInvitation} from "./invitation-legacy.ts";
import {accountOpenApi} from "./openapi.ts";

const id = "44444444-4444-4444-8444-444444444444";
const key = "55555555-5555-4555-8555-555555555555";
// The permanent-delete facade must preserve explicit confirmation and bind all
// execution to the database-issued operation, never a submitted actor/path.
Deno.test(
    "deletion rejects unconfirmed or injected requests before any RPC",
    async () => {
        const {handler, request, calls} = fixture();
        for (const payload of [
            {plan_id: id, request_id: key},
            {plan_id: id, request_id: key, confirmation: "yes"},
            {plan_id: id, request_id: key, confirmation: "DELETE", actor_id: id},
        ]) {
            calls.length = 0;
            assert.equal(
                (await handler(request("v1/deletions/confirm", "POST", payload)))
                    .status,
                400,
            );
            assert.deepEqual(calls, ["authenticate"]);
        }
        assert.equal(
            (await handler(request("v1/deletions/operations/invalid", "POST", {})))
                .status,
            400,
        );
        assert.equal(
            (
                await handler(
                    request(`v1/deletions/operations/${id}`, "POST", {paths: []}),
                )
            ).status,
            400,
        );
    },
);
Deno.test(
    "confirmed operation uses caller token and reports pending until worker completion",
    async () => {
        let complete = false;
        const {handler, request} = fixture({
            rpc: async (token, name, args) => {
                assert.equal(token, "test-token");
                assert.equal(name, "deletion_confirm");
                assert.deepEqual(args, {
                    p_plan_id: id,
                    p_request_id: key,
                    p_confirmation: "DELETE",
                });
                return {
                    data: {operation_id: key, status: "pending", kind: "job", id},
                };
            },
            executeDeletion: async (token, operationId) => {
                assert.equal(token, "test-token");
                assert.equal(operationId, key);
                return {
                    operation_id: key,
                    status: complete ? "completed" : "pending",
                    kind: "job",
                    id,
                };
            },
        });
        const payload = {plan_id: id, request_id: key, confirmation: "DELETE"};
        assert.equal(
            (await handler(request("v1/deletions/confirm", "DELETE", {...payload, confirmation: "no"}))).status,
            400,
        );
        const pending = await handler(
            request("v1/deletions/confirm", "DELETE", payload),
        );
        assert.equal(pending.status, 202);
        assert.equal((await pending.json()).status, "pending");
        complete = true;
        assert.equal(
            (await handler(request(`v1/deletions/operations/${key}`, "POST", {})))
                .status,
            200,
        );
    },
);
Deno.test(
    "deletion conflicts, permission loss and worker outages never return success",
    async () => {
        for (const [code, status] of [
            ["42501", 403],
            ["40001", 409],
            ["23503", 409],
            ["22023", 400],
            ["XX000", 503],
        ] as const) {
            const {handler, request} = fixture({
                rpc: async () => ({data: null, error: {code}}),
            });
            assert.equal(
                (
                    await handler(
                        request("v1/deletions/preview", "POST", {kind: "job", id}),
                    )
                ).status,
                status,
            );
        }
        const {handler, request} = fixture({
            executeDeletion: async () => {
                throw new Error("deletion_unavailable");
            },
        });
        const failed = await handler(
            request(`v1/deletions/operations/${id}`, "POST", {}),
        );
        assert.equal(failed.status, 503);
        assert.deepEqual(await failed.json(), {error: "deletion_unavailable"});
    },
);
Deno.test(
    "deletion target list bounds and exact kind dispatch stay caller scoped",
    async () => {
        const {handler, request, calls} = fixture({
            rpc: async (token, name, args) => {
                assert.equal(token, "test-token");
                assert.equal(name, "deletion_resources");
                assert.deepEqual(args, {
                    p_kind: "job",
                    p_query: "Own",
                    p_cursor: null,
                    p_limit: 25,
                });
                return {data: {items: [], next_cursor: null}};
            },
        });
        for (const path of [
            "kind=jobs;drop",
            "kind=job&limit=101",
            "kind=job&cursor=forged",
        ]) {
            assert.equal(
                (await handler(request(`v1/deletions/resources?${path}`))).status,
                400,
            );
        }
        assert.equal(
            (await handler(request("v1/deletions/resources?kind=job&q=Own"))).status,
            200,
        );
        assert.ok(calls.length > 0);
    },
);
Deno.test(
    "committed confirmation retains an operation receipt when external cleanup fails",
    async () => {
        const {handler, request} = fixture({
            rpc: async () => ({
                data: {operation_id: key, kind: "document", id, status: "pending"},
            }),
            executeDeletion: async () => {
                throw new Error("deletion_unavailable");
            },
        });
        const result = await handler(
            request("v1/deletions/confirm", "POST", {
                plan_id: id,
                request_id: key,
                confirmation: "DELETE",
            }),
        );
        assert.equal(result.status, 202);
        assert.deepEqual(await result.json(), {
            operation_id: key,
            kind: "document",
            id,
            status: "pending",
        });
    },
);
Deno.test(
    "completed confirmation retries do not depend on external providers",
    async () => {
        const {handler, request} = fixture({
            rpc: async () => ({
                data: {operation_id: key, kind: "document", id, status: "completed"},
            }),
            executeDeletion: async () => {
                throw new Error("must_not_execute");
            },
        });
        const result = await handler(
            request("v1/deletions/confirm", "POST", {
                plan_id: id,
                request_id: key,
                confirmation: "DELETE",
            }),
        );
        assert.equal(result.status, 200);
        assert.equal((await result.json()).status, "completed");
    },
);

// Create controlled owned fixtures with replaceable external responses.
function fixture(overrides: Partial<AccountDependencies> = {}) {
    const calls: string[] = [];
    const handler = createAccountHandler({
        origins: ["http://127.0.0.1:5273"],
        appOrigin: "http://127.0.0.1:5273",
        invitationsEnabled: true,
        openapi: accountOpenApi,
        canPublishOpenApi: () => Promise.resolve(true),
        authenticate: async () => {
            calls.push("authenticate");
            return true;
        },
        rpc: async (_token, name) => {
            calls.push(name);
            return {
                data:
                    name === "reserve_account_invitation"
                        ? {status: "reserved", invitation_id: id}
                        : name === "reserve_company_participant_invitation"
                            ? {status: "requested", request_id: key}
                            : {ok: true},
                error: null,
            };
        },
        privilegedRpc: async (name) => {
            calls.push(`privileged:${name}`);
            return {data: {deliver: false}, error: null};
        },
        sendInvitation: async () => {
            calls.push("send");
            return id;
        },
        completeInvitation: async (_id, _user, _name, success) => {
            calls.push(success ? "complete" : "fail");
        },
        ...overrides,
    });
    const request = (
        path: string,
        method = "GET",
        payload?: unknown,
        headers: Record<string, string> = {},
    ) =>
        new Request(`http://localhost/functions/v1/accounts/${path}`, {
            method,
            headers: {
                Authorization: "Bearer test-token",
                ...(payload === undefined
                    ? {}
                    : {"Content-Type": "application/json"}),
                ...headers,
            },
            ...(payload === undefined ? {} : {body: JSON.stringify(payload)}),
        });
    return {handler, calls, request};
}

Deno.test(
    "invite contracts bind roles/organisation and reject actor/permission injection",
    () => {
        assert.equal(
            parseInvitation({
                email: " A@example.invalid ",
                role: "lecturer",
                idempotency_key: key,
            })?.email,
            "a@example.invalid",
        );
        assert.equal(
            parseInvitation({
                email: "a@example.invalid",
                role: "client",
                idempotency_key: key,
            })?.organisation_id,
            null,
        );
        assert.equal(
            parseInvitation({
                email: "a@example.invalid",
                role: "lecturer",
                organisation_id: id,
                idempotency_key: key,
            }),
            null,
        );
        assert.equal(
            parseInvitation({
                email: "a@example.invalid",
                role: "lecturer",
                actor_id: id,
                idempotency_key: key,
            }),
            null,
        );
        assert.equal(
            parseInvitation({
                email: "a@example.invalid",
                role: "superadmin",
                idempotency_key: key,
            }),
            null,
        );
    },
);
Deno.test("company invite parser fixes the role to participant and its organization", () => {
    const parsed = parseCompanyParticipantInvitation({
        email: " Person@example.invalid ",
        display_name: " Fictional participant ",
        organisation_id: id,
        idempotency_key: key,
    });
    assert.deepEqual(parsed, {
        email: "person@example.invalid",
        display_name: "Fictional participant",
        role: "participant",
        organisation_id: id,
        idempotency_key: key,
    });
    assert.deepEqual(
        parseCompanyParticipantInvitation({
            email: "person@example.invalid",
            display_name: "Fictional participant",
            organisation_id: id,
            idempotency_key: key,
            role: "admin",
        }),
        null,
    );
});
Deno.test("company invitation response is generic when no email delivery is reserved", async () => {
    const f = fixture();
    const response = await f.handler(
        f.request("v1/company-participant-invitations", "POST", {
            email: "existing@example.invalid",
            display_name: "Fictional existing person",
            organisation_id: id,
            idempotency_key: key,
        }),
    );
    assert.deepEqual(response.status, 202);
    assert.deepEqual(await response.json(), {status: "requested"});
    assert.deepEqual(f.calls, [
        "authenticate",
        "reserve_company_participant_invitation",
        "privileged:claim_company_participant_invitation",
    ]);
    assert.deepEqual(f.calls.includes("send"), false);
});
Deno.test("company participant invitation delivery stays service-only and returns no account details", async () => {
    for (const receiptFailed of [false, true]) {
        const privilegedCalls: string[] = [];
        const diagnostics: string[] = [];
        const f = fixture({
            privilegedRpc: async (name, args) => {
                privilegedCalls.push(name);
                if (name === "claim_company_participant_invitation") {
                    assert.deepEqual(args, {p_request_id: key});
                    return {
                        data: {
                            deliver: true,
                            request_id: key,
                            invitation_id: id,
                            email: "person@example.invalid",
                            display_name: "Fictional participant",
                            role: "participant",
                            organisation_id: key,
                            idempotency_key: id,
                        },
                        error: null,
                    };
                }
                assert.deepEqual(args, {p_request_id: key, p_success: true});
                return {data: null, error: receiptFailed ? {details: "private receipt data"} : null};
            },
        });
        const response = await f.handler(
            f.request("v1/company-participant-invitations", "POST", {
                email: "person@example.invalid",
                display_name: "Fictional participant",
                organisation_id: key,
                idempotency_key: id,
            }),
            (severity, event) => diagnostics.push(`${severity}:${event}`),
        );
        assert.deepEqual(diagnostics, [
            "info:company_invitation_provider_accepted",
            receiptFailed ? "warn:company_invitation_receipt_failed" : "info:company_invitation_sent_recorded",
        ]);
        assert.deepEqual(response.status, 202);
        assert.deepEqual(await response.json(), {status: "requested"});
        assert.deepEqual(privilegedCalls, [
            "claim_company_participant_invitation",
            "finish_company_participant_invitation",
        ]);
        assert.deepEqual(f.calls.includes("send"), true);
        assert.deepEqual(f.calls.includes("complete"), true);
    }
});
Deno.test(
    "valid bearer CLI requests work without Origin; foreign origins fail before auth",
    async () => {
        const {handler, request, calls} = fixture();
        assert.equal((await handler(request("v1/me"))).status, 200);
        assert.deepEqual(calls, ["authenticate", "account_me"]);
        calls.length = 0;
        assert.equal(
            (
                await handler(
                    request("v1/me", "GET", undefined, {
                        Origin: "https://foreign.invalid",
                    }),
                )
            ).status,
            403,
        );
        assert.equal(calls.length, 0);
        const preflight = await handler(
            new Request("http://localhost/accounts/v1/me", {
                method: "OPTIONS",
                headers: {Origin: "http://127.0.0.1:5273"},
            }),
        );
        assert.equal(preflight.status, 204);
        assert.match(
            preflight.headers.get("Access-Control-Allow-Methods")!,
            /DELETE/,
        );
    },
);
Deno.test(
    "missing and inactive credentials cannot reach account data",
    async () => {
        const {handler, calls} = fixture({authenticate: async () => false});
        assert.equal(
            (await handler(new Request("http://localhost/accounts/v1/me"))).status,
            401,
        );
        assert.equal(calls.length, 0);
        assert.equal(
            (
                await handler(
                    new Request("http://localhost/accounts/v1/me", {
                        headers: {Authorization: "Bearer invalid"},
                    }),
                )
            ).status,
            401,
        );
        assert.equal(calls.length, 0);
    },
);
Deno.test(
    "directory pagination and role IDs reject malformed payloads before mutation",
    async () => {
        const {handler, request, calls} = fixture();
        assert.equal((await handler(request("v1/users?limit=null"))).status, 400);
        assert.equal((await handler(request("v1/users?offset=-1"))).status, 400);
        assert.equal(
            (
                await handler(
                    request("v1/users/not-a-uuid/roles", "PUT", {roles: ["admin"]}),
                )
            ).status,
            400,
        );
        assert.equal(
            (
                await handler(
                    request(`v1/users/${id}/roles`, "PUT", {
                        roles: ["admin"],
                        actor_id: id,
                    }),
                )
            ).status,
            400,
        );
        assert.equal(
            calls.some((name) => name === "set_account_roles"),
            false,
        );
    },
);
Deno.test(
    "reviewed role changes use the checked account path and preserve placement parameters",
    async () => {
        const classId = "66666666-6666-4666-8666-666666666666";
        const {handler, request} = fixture({
            rpc: async (token, name, args) => {
                assert.equal(token, "test-token");
                assert.equal(name, "set_account_roles_checked");
                assert.deepEqual(args, {
                    p_user_id: id,
                    p_roles: ["lecturer", "participant", "client"],
                    p_expected_roles: ["lecturer"],
                    p_organisation_id: key,
                    p_participant_organisation_id: key,
                    p_participant_class_id: classId,
                });
                return {data: null, error: {code: "PT409"}};
            },
        });
        const response = await handler(request(`v1/users/${id}/roles`, "PUT", {
            roles: ["lecturer", "participant", "client"],
            expected_roles: ["lecturer"],
            organisation_id: key,
            participant_placement: {organisation_id: key, class_id: classId},
        }));
        assert.equal(response.status, 409);
        assert.deepEqual(await response.json(), {error: "account_access_conflict"});
    },
);

Deno.test(
    "invalid reviewed role sets never reach the role writer",
    async () => {
        const {handler, request, calls} = fixture();
        for (const expected_roles of [null, "lecturer", ["unavailable"], ["owner"], Array(8).fill("guest")]) {
            calls.length = 0;
            const response = await handler(request(`v1/users/${id}/roles`, "PUT", {
                roles: ["lecturer"],
                expected_roles,
            }));
            assert.equal(response.status, 400);
            assert.deepEqual(calls, ["authenticate"]);
        }
    },
);

Deno.test("retired owner role cannot be invited or assigned through the account API", async () => {
    const {handler, request, calls} = fixture();
    const invitation = {email: "fictional@example.invalid", role: "owner", idempotency_key: key};
    assert.equal((await handler(request("v1/invitations", "POST", invitation))).status, 400);
    assert.deepEqual(calls.splice(0), ["authenticate"]);
    assert.equal((await handler(request(`v1/users/${id}/roles`, "PUT", {roles: ["owner"]}))).status, 400);
    assert.deepEqual(calls, ["authenticate"]);
    const schema = JSON.stringify(accountOpenApi);
    assert.match(schema, /"enum":\["admin","management"/);
    assert.doesNotMatch(schema, /"owner"/);
});

Deno.test(
    "database permission rejection remains a real forbidden response",
    async () => {
        const {handler, request} = fixture({
            rpc: async () => ({data: null, error: {code: "42501"}}),
        });
        const response = await handler(
            request(`v1/users/${id}/roles`, "PUT", {roles: ["admin"]}),
        );
        assert.equal(response.status, 403);
        assert.deepEqual(await response.json(), {
            error: "permission_required",
        });
    },
);
Deno.test(
    "invitation durable reservation precedes external send and server completion",
    async () => {
        const {handler, request, calls} = fixture();
        const response = await handler(
            request("v1/invitations", "POST", {
                email: "new@example.invalid",
                role: "guest",
                idempotency_key: key,
            }),
        );
        assert.equal(response.status, 200);
        assert.deepEqual(calls, [
            "authenticate",
            "reserve_account_invitation",
            "send",
            "complete",
        ]);
        assert.equal((await response.json()).status, "sent");
    },
);
Deno.test(
    "durable retry/conflict/throttle results never send another email",
    async () => {
        for (const status of [
            "already_sent",
            "in_progress",
            "failed",
            "idempotency_conflict",
            "throttled",
        ]) {
            const {handler, request, calls} = fixture({
                rpc: async () => ({data: {status, invitation_id: id}}),
            });
            const response = await handler(
                request("v1/invitations", "POST", {
                    email: "new@example.invalid",
                    role: "guest",
                    idempotency_key: key,
                }),
            );
            assert.equal(
                response.status,
                status === "throttled"
                    ? 429
                    : status === "idempotency_conflict"
                        ? 409
                        : 200,
            );
            assert.equal(calls.includes("send"), false);
        }
    },
);
Deno.test(
    "uncertain send records failure; uncertain completion never reports sent",
    async () => {
        const failure = fixture({
            sendInvitation: async () => {
                throw new Error("uncertain network");
            },
        });
        const body = {
            email: "new@example.invalid",
            role: "guest",
            idempotency_key: key,
        };
        assert.equal(
            (await failure.handler(failure.request("v1/invitations", "POST", body)))
                .status,
            502,
        );
        assert.equal(failure.calls.includes("fail"), true);
        const uncertain = fixture({
            completeInvitation: async () => {
                throw new Error("completion unavailable");
            },
        });
        assert.equal(
            (
                await uncertain.handler(
                    uncertain.request("v1/invitations", "POST", body),
                )
            ).status,
            503,
        );
        assert.equal(uncertain.calls.includes("send"), true);
    },
);
Deno.test(
    "bounded JSON bodies and wrong methods never masquerade as a saved account",
    async () => {
        const {handler, request, calls} = fixture();
        assert.equal(
            (await handler(request("v1/me", "PATCH", {bio_de: "x".repeat(17000)})))
                .status,
            413,
        );
        for (const contentType of ["text/plain", "application/json-invalid"]) {
            const reply = await handler(new Request("http://localhost/accounts/v1/me", {
                method: "PATCH",
                headers: {Authorization: "Bearer token", "Content-Type": contentType},
                body: "{}",
            }));
            assert.equal(reply.status, 415);
            assert.deepEqual(await reply.json(), {error: "json_required"});
        }
        assert.equal(
            (
                await handler(
                    request(`v1/users/${id}/status`, "PATCH", {
                        active: false,
                        role: "admin",
                    }),
                )
            ).status,
            400,
        );
        assert.equal(calls.includes("set_user_active"), false);
        assert.equal((await handler(request("v1/me", "POST", {}))).status, 405);
        assert.equal((await handler(request("v1/unknown"))).status, 404);
    },
);
Deno.test(
    "client organisation assignment/revocation dispatch exact current actor RPC",
    async () => {
        const seen: unknown[] = [];
        const {handler, request} = fixture({
            rpc: async (_token, name, args) => {
                seen.push({name, args});
                return {data: null};
            },
        });
        for (const method of ["PUT", "DELETE"]) {
            assert.equal(
                (await handler(request(`v1/users/${id}/organisations/${key}`, method)))
                    .status,
                200,
            );
        }
        assert.deepEqual(seen, [
            {
                name: "manage_client_organisation",
                args: {p_user_id: id, p_organisation_id: key, p_remove: false},
            },
            {
                name: "manage_client_organisation",
                args: {p_user_id: id, p_organisation_id: key, p_remove: true},
            },
        ]);
    },
);
Deno.test(
    "OpenAPI is a non-secret schema and all data responses disable caching",
    async () => {
        const {handler, request} = fixture();
        const schema = await handler(
            new Request("http://localhost/accounts/openapi.json"),
        );
        assert.equal(schema.status, 200);
        assert.equal((await schema.json()).openapi, "3.1.0");
        const response = await handler(request("v1/me"));
        assert.match(response.headers.get("Cache-Control")!, /no-store/);
        assert.equal(response.headers.get("X-Content-Type-Options"), "nosniff");
    },
);
Deno.test("Static internal OpenAPI is unavailable to customer editions or an unavailable edition authority", async () => {
    const url = "http://localhost/accounts/openapi.json";
    const customer = fixture({canPublishOpenApi: () => Promise.resolve(false)});
    const missingAuthority = fixture({canPublishOpenApi: undefined});
    const failedAuthority = fixture({
        canPublishOpenApi: () => Promise.reject(new Error("temporary_backend_error")),
    });
    for (const [test, code, error] of [
        [customer, 404, "not_found"],
        [missingAuthority, 404, "not_found"],
        [failedAuthority, 503, "service_unavailable"],
    ] as const) {
        const reply = await test.handler(new Request(url));
        assert.equal(reply.status, code);
        assert.deepEqual(await reply.json(), {error});
        assert.match(reply.headers.get("cache-control") ?? "", /no-store/);
    }
});

Deno.test("corrected invitation binds frozen reservation fields to a single authorized send", async () => {
    let sent = false;
    const fixedEmail = "corrected@example.invalid";
    const { handler, request } = fixture({
        rpc: async (token, name, args) => {
            assert.equal(token, "test-token");
            assert.equal(name, "reserve_invitation_delivery_retry");
            assert.deepEqual(args, { p_invitation_id: id, p_email: fixedEmail, p_request_id: key });
            return { data: sent
                ? {status: "already_sent", invitation_id: key}
                : {status: "reserved", invitation_id: key, email: fixedEmail, display_name: "Fictional invite",
                    role: "client", organisation_id: id} };
        },
        sendInvitation: async (invitation) => {
            assert.equal(sent, false);
            sent = true;
            assert.deepEqual(invitation, {
                email: fixedEmail, display_name: "Fictional invite", role: "client",
                organisation_id: id, idempotency_key: key,
            });
            return id;
        },
    });
    const path = `v1/invitations/${id}/retry`;
    const payload = { email: fixedEmail, idempotency_key: key };
    assert.equal((await handler(request(path, "POST", {...payload, role: "owner"}))).status, 400);
    assert.equal((await handler(request(path, "POST", payload))).status, 200);
    assert.equal((await (await handler(request(path, "POST", payload))).json()).status, "already_sent");
});

Deno.test("only exact pre-send Auth rejections become retryable", async () => {
    for (const [error, expected] of [
        [{status: 429, code: "over_email_send_rate_limit"}, true],
        [{status: 422, code: "email_address_invalid"}, true],
        [{status: 502, code: "email_address_invalid"}, false],
        [new Error("Connection closed after sending"), false],
    ] as const) {
        const {handler, request} = fixture({
            rpc: async () => ({data: {status: "reserved", invitation_id: id}}),
            sendInvitation: async () => { throw error; },
            rejectInvitationDelivery: async (invitation, definite) => {
                assert.equal(invitation, id);
                assert.equal(definite, expected);
            },
        });
        const response = await handler(request("v1/invitations", "POST", {
            email: "original@example.invalid", idempotency_key: key,
        }));
        assert.equal(response.status, 502);
        assert.equal((await response.json()).status, "failed");
    }
});

Deno.test("Academy retries use the original reviewed organization and normal native account completion", async () => {
    const email = "academy-fixed@example.invalid";
    let sends = 0;
    const {handler, request} = fixture({
        authenticate: async () => { throw new Error("Internal authentication is unavailable in Academy"); },
        authenticateAcademy: async () => true,
        rpc: async (token, operation, args) => {
            assert.equal(token, "test-token");
            assert.equal(operation, "academy_reserve_invitation_delivery_retry");
            assert.deepEqual(args, {p_invitation_id: id, p_email: email, p_request_id: key});
            return {data: {
                creation_id: key, status: sends ? "created" : "reserved", user_id: id,
                email, display_name: "Fictional participant", role: "participant", organisation_id: id,
            }};
        },
        privilegedRpc: async (name, args) => {
            assert.equal(name, "finish_academy_account");
            assert.deepEqual(args, {p_creation_id: key, p_user_id: id, p_decision: "complete"});
            return {data: {status: "created", user_id: id}};
        },
        removeCreatedAccount: async () => { throw new Error("No compensating deletion should occur"); },
        sendInvitation: async (invitation) => {
            sends++;
            assert.deepEqual(invitation, {
                email, display_name: "Fictional participant", role: "participant",
                organisation_id: id, idempotency_key: key,
            });
            return id;
        },
    });
    const endpoint = `v1/academy/invitations/${id}/retry`;
    const input = {email, idempotency_key: key};
    assert.equal((await handler(request(endpoint, "POST", {...input, organisation_id: key}))).status, 400);
    assert.equal((await handler(request(endpoint, "POST", input))).status, 201);
    assert.equal((await handler(request(endpoint, "POST", input))).status, 200);
    assert.equal(sends, 1);
});

Deno.test("a corrected company invitation can send only a claimed original class dispatch", async () => {
    const actorEdgeAddress = "corrected-class@example.invalid";
    const dispatchId = "6620e4ec-bb36-4516-ac0e-974fb3698bc3";
    const company = "a03d22ee-beaf-487a-a558-fc3d01da0d6b";
    let claimed = false;
    const observations: string[] = [];
    const diagnostics: string[] = [];
    const { handler, request } = fixture({
        rpc: async (token, operation, args) => {
            assert.equal(token, "test-token");
            assert.equal(operation, "reserve_invitation_delivery_retry");
            assert.deepEqual(args, {p_invitation_id: id, p_email: actorEdgeAddress, p_request_id: key});
            return {data: claimed ? {status: "in_progress", invitation_id: id} :
                {status: "reserved", dispatch_id: dispatchId, invitation_id: id}};
        },
        privilegedRpc: async (name, args) => {
            observations.push(name);
            assert.equal(args?.p_request_id, dispatchId);
            if (name === "claim_company_participant_invitation") {
                claimed = true;
                return {data: {
                    deliver: true, invitation_id: id, organisation_id: company, role: "participant",
                    email: actorEdgeAddress, display_name: "Fictional participant", idempotency_key: key,
                }};
            }
            assert.equal(args?.p_success, false);
            return {data: null};
        },
        sendInvitation: async (invitation) => {
            observations.push("send");
            assert.equal(invitation.organisation_id, company);
            assert.equal(invitation.role, "participant");
            throw {status: 422, code: "email_address_invalid"};
        },
        rejectInvitationDelivery: async (invitationId, definite) => {
            observations.push("rejected");
            assert.equal(invitationId, id);
            assert.equal(definite, true);
        },
    });
    const path = `v1/invitations/${id}/retry`;
    const body = {email: actorEdgeAddress, idempotency_key: key};
    assert.equal((await handler(request(path, "POST", {...body, class_id: company}))).status, 400);
    const report = (severity: string, event: string) => diagnostics.push(`${severity}:${event}`);
    assert.equal((await handler(request(path, "POST", body), report)).status, 502);
    assert.equal((await handler(request(path, "POST", body), report)).status, 200);
    assert.deepEqual(diagnostics, [
        "warn:company_invitation_rejected", "info:company_invitation_failure_recorded",
    ]);
    assert.deepEqual(observations, [
        "claim_company_participant_invitation", "send", "rejected", "finish_company_participant_invitation",
    ]);
});

Deno.test("password-based account creation logs the access mail outcome without passing its address to audit", async () => {
    for (const requested of [true, false]) {
        const seen: Array<{name: string; args: unknown}> = [];
        const {handler, request} = fixture({
            rpc: async (_token, name) => {
                assert.equal(name, "reserve_account_creation");
                return {data: {status: "reserved", creation_id: key}};
            },
            createAccount: async () => id,
            completeAccount: async () => {},
            removeCreatedAccount: async () => {},
            sendAccountAccess: async (email) => {
                assert.equal(email, "new-account@example.invalid");
                if (!requested) throw new Error("fictional mail transport failure");
            },
            privilegedRpc: async (name, args) => {
                seen.push({name, args});
                return {data: null};
            },
        });
        const response = await handler(request("v1/users", "POST", {
            role: "lecturer",
            email: "new-account@example.invalid",
            display_name: "Fictional account",
            idempotency_key: key,
            password: "Fictional-Strong-2026!",
        }));
        assert.equal(response.status, 201);
        assert.equal((await response.json()).access_email, requested ? "requested" : "failed");
        assert.deepEqual(seen, [{
            name: "_record_account_access_mail",
            args: {p_creation_id: key, p_requested: requested},
        }]);
    }
});
