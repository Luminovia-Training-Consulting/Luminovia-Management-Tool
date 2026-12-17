// @vitest-environment node
/** Exercise the published account OpenAPI request and response contract against representative payloads. */
import { expect, it } from "vitest";
import { z } from "zod";
import accountOpenApi from "../../../backend/src/contracts/accounts.json" with { type: "json" };

const creationId = "11111111-1111-4111-8111-111111111111";
const userId = "33333333-3333-4333-8333-333333333333";
const password = "Aa1!aaaa";

const payload = {
  email: "fictional-user@example.invalid",
  display_name: "Fictional user",
  role: "admin",
  organisation_id: null,
  idempotency_key: "22222222-2222-4222-8222-222222222222",
  password,
};

it("documents the same password bounds and character classes enforced by account creation", () => {
  const schema = accountOpenApi.paths["/v1/users"].post.requestBody.content[
    "application/json"
  ].schema as {
    properties: {
      password: { minLength: number; maxLength: number; pattern: string };
    };
  };

  expect(schema.properties.password).toMatchObject({
    minLength: 8,
    maxLength: 128,
  });
  const policy = new RegExp(schema.properties.password.pattern);
  expect(policy.test("Aa1!aaaa")).toBe(true);
  expect(policy.test("Aa1 aaaa")).toBe(false);
});

it("documents the display identifier in the capability-authorized account directory", () => {
  const response = accountOpenApi.paths["/v1/users"].get.responses["200"] as {
    content: {
      "application/json": {
        schema: {
          properties: {
            items: {
              items: {
                properties: {
                  luminovia_user_id: { type: string; description: string };
                };
              };
            };
          };
        };
      };
    };
  };

  expect(
    response.content["application/json"].schema.properties.items.items,
  ).toHaveProperty("properties.luminovia_user_id.type", "string");
  expect(
    response.content["application/json"].schema.properties.items.items
      .properties.luminovia_user_id.description,
  ).toMatch(/not an account lookup/i);
  expect(accountOpenApi.paths["/v1/users"].get.description).toMatch(
    /users\.manage/,
  );
});

function successSchema(
  path: keyof typeof accountOpenApi.paths,
  method: string,
  status = 200,
) {
  const methods = accountOpenApi.paths[path] as Record<
    string,
    {
      responses: Record<
        number,
        { content?: Record<string, { schema: unknown }> }
      >;
    }
  >;
  const schema =
    methods[method].responses[status].content?.["application/json"].schema;
  expect(schema).toBeDefined();
  return z.fromJSONSchema(schema as z.core.JSONSchema.JSONSchema);
}

it("validates request payload and HTTP account, role, invitation and deletion responses against the published schema", () => {
  const createSchema = z.fromJSONSchema(
    accountOpenApi.paths["/v1/users"].post.requestBody.content[
      "application/json"
    ].schema as z.core.JSONSchema.JSONSchema,
  );
  expect(createSchema.safeParse(payload).success).toBe(true);
  expect(
    createSchema.safeParse({ ...payload, password: "Aa1!aaa" }).success,
  ).toBe(false);

  const account = {
    profile: {
      id: userId,
      luminovia_user_id: "LV-ABCD-1234-5678-9012-BCDE",
      display_name: "Fictional user",
      bio_de: "",
      bio_en: "",
      phone: null,
      time_zone: "UTC",
      locale: "en",
      active: true,
      created_at: "2040-05-01T10:00:00Z",
      email: "fictional-user@example.invalid",
    },
    roles: ["lecturer"],
    permissions: [],
  };
  const operation = {
    operation_id: creationId,
    status: "completed" as const,
    kind: "job",
    id: userId,
  };
  const pending = { ...operation, status: "pending" };
  const created = {
    status: "created",
    creation_id: creationId,
    user_id: userId,
  };
  const invitation = { status: "in_progress" };
  const roles = [{ role: "lecturer", permissions: [], assignable: true }];
  const access = { can_admin: true, kinds: ["job", "account"] };
  const resources = {
    items: [
      {
        id: userId,
        kind: "job",
        label: "Fictional job",
        owner_label: "",
        can_delete: true,
      },
    ],
    next_cursor: null,
  };
  const preview = {
    plan_id: creationId,
    id: userId,
    kind: "job",
    label: "Fictional job",
    counts: { "public.jobs": 1 },
    blockers: [{ code: "depends_on", kind: "invoice", count: 2 }],
    can_confirm: false,
    expires_at: "2040-05-01T10:00:00Z",
  };
  const operations = { items: [pending] };

  const verify = (
    template: keyof typeof accountOpenApi.paths,
    method: string,
    data: unknown,
    status = 200,
  ) => {
    expect(
      successSchema(template, method.toLowerCase(), status).safeParse(data)
        .success,
    ).toBe(true);
  };

  verify("/v1/me", "GET", account);
  verify("/v1/me", "PATCH", account);
  verify("/v1/roles", "GET", roles);
  verify("/v1/users", "POST", created, 201);
  verify("/v1/users/{id}/roles", "PUT", { id: userId, roles: ["lecturer"] });
  verify("/v1/users/{id}/roles", "PUT", null);
  verify("/v1/users/{id}/organisations/{organisationId}", "PUT", null);
  verify("/v1/users/{id}/organisations/{organisationId}", "DELETE", null);
  verify("/v1/invitations", "POST", invitation);
  verify("/v1/deletions/access", "GET", access);
  verify("/v1/deletions/resources", "GET", resources);
  verify("/v1/deletions/preview", "POST", preview);
  verify("/v1/deletions/operations", "GET", operations);
  verify("/v1/deletions/confirm", "POST", operation);
  verify("/v1/deletions/operations/{id}", "POST", operation);
  verify("/v1/deletions/confirm", "POST", pending, 202);
  verify("/v1/deletions/operations/{id}", "POST", pending, 202);
  expect(
    successSchema("/v1/deletions/confirm", "post").safeParse(pending).success,
  ).toBe(false);
  expect(
    successSchema("/v1/me", "get").safeParse({
      ...account,
      service_role_key: "forbidden",
    }).success,
  ).toBe(false);
});
