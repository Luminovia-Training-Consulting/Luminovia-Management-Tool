// @vitest-environment node
/** Verify the published RPC descriptions keep the replayed transport and edition boundaries. */
import { describe, expect, it } from "vitest";
import { z } from "zod";
import catalogue from "../../../data/native-rpc.generated.json";
import { internalInstallationBrand } from "../../lib/installation-brand";
import { chatOperationDocumentation } from "./chat-operation-documentation";
import { commercialOperationDocumentation } from "./commercial-operation-documentation";
import { courseContentOperationDocumentation } from "./course-content-operation-documentation";
import { portalOpenApi } from "./contract";
import { knowledgeOperationDocumentation } from "./knowledge-operation-documentation";
import { operationsRpcDocumentation } from "./operations-rpc-documentation";
import { trainingBlockOperationDocumentation } from "./training-block-operation-documentation";

type Documentation = {
  summary: string;
  parameters?: Record<string, unknown>;
  required?: readonly string[];
  result?: unknown;
};
type Operation = {
  operationId: string;
  description: string;
  requestBody: {
    content: {
      "application/json": { schema: z.core.JSONSchema.JSONSchema };
    };
  };
  responses: Record<string, { description: string; content?: unknown }>;
  "x-luminovia-rest-gate": {
    postgresRole: string;
    operationalSession: boolean;
    participantSession: boolean;
    guestSession: boolean;
  };
};

const backend = "https://portal.example.invalid/backend";
const id = "21d62545-1673-41e8-bab9-15a7957ddb73";
const path = (name: string) => `/rest/v1/rpc/${name}`;
const definitions: [string, Documentation][] = [
  ...Object.entries(chatOperationDocumentation),
  ...Object.entries(commercialOperationDocumentation),
  ...Object.entries(courseContentOperationDocumentation),
  ...Object.entries(knowledgeOperationDocumentation),
  ...Object.entries(operationsRpcDocumentation),
  ...Object.entries(trainingBlockOperationDocumentation),
];
const native = catalogue as Record<
  string,
  {
    participant: boolean;
    guest: boolean;
    overloads: {
      request: { properties: Record<string, unknown>; required: string[] };
      void?: boolean;
    }[];
  }
>;
const internal = portalOpenApi(backend);
const operation = (name: string) =>
  internal.paths[path(name)].post as Operation;
const input = (name: string) =>
  z.fromJSONSchema(
    operation(name).requestBody.content["application/json"].schema,
  );

describe("internal operation documentation", () => {
  it("covers the reviewed native operations and keeps deprecated operations download-only", () => {
    expect(new Set(definitions.map(([name]) => name)).size).toBe(
      definitions.length,
    );
    expect(definitions).toHaveLength(95);
    for (const includeNonInteractive of [true, false]) {
      const document = portalOpenApi(backend, includeNonInteractive);
      const generic = Object.entries(document.paths).filter(([, methods]) =>
        Object.values(methods).some(
          (method) =>
            typeof method === "object" &&
            method !== null &&
            "description" in method &&
            typeof method.description === "string" &&
            method.description.startsWith("Native PostgREST operation used"),
        ),
      );
      expect(generic.map(([name]) => name)).toEqual([]);
      for (const [name, documentation] of definitions) {
        const entry = native[name];
        expect(entry, name).toBeDefined();
        if (
          !includeNonInteractive &&
          (operation(name) as Operation & { deprecated?: boolean }).deprecated
        ) {
          expect(document.paths[path(name)], name).toBeUndefined();
          continue;
        }
        const current = document.paths[path(name)].post as Operation;
        expect(current).toMatchObject({
          operationId: `native_${name}`,
          "x-luminovia-rest-gate": {
            postgresRole: "authenticated",
            operationalSession: true,
            participantSession: entry.participant,
            guestSession: entry.guest,
          },
        });
        const availableParameters = entry.overloads.flatMap(({ request }) =>
          Object.keys(request.properties),
        );
        for (const key of [
          ...Object.keys(documentation.parameters ?? {}),
          ...(documentation.required ?? []),
        ]) {
          expect(availableParameters, name).toContain(key);
        }
        expect(Boolean(current.responses["204"]), name).toBe(
          entry.overloads.some((overload) => overload.void),
        );
        expect(Boolean(current.responses["200"]), name).toBe(
          entry.overloads.some((overload) => !overload.void),
        );
        if (documentation.result)
          expect(current.responses["200"]?.content, name).toBeDefined();
      }
    }
  });

  it("requires a company, file and explicit framework agreement decision", () => {
    const review = input("review_organisation_contract");
    const agreement = { p_organisation_id: id, p_document_id: id };
    expect(review.safeParse(agreement).success).toBe(false);
    expect(review.safeParse({ ...agreement, p_approved: false }).success).toBe(
      true,
    );
    expect(
      review.safeParse({
        ...agreement,
        p_approved: true,
        p_valid_until: "2030-12-31",
      }).success,
    ).toBe(true);
    expect(
      review.safeParse({
        ...agreement,
        p_approved: true,
        p_valid_until: "2030-13-31",
      }).success,
    ).toBe(false);
    expect(
      operation("review_organisation_contract").responses["204"],
    ).toBeDefined();
    expect(
      operation("organisation_contracts").responses["200"].content,
    ).toMatchObject({
      "application/json": {
        schema: {
          properties: {
            can_review: { type: "boolean" },
            items: {
              items: {
                properties: {
                  approved: { type: "boolean" },
                  valid_until: { format: "date" },
                  active: { type: "boolean" },
                },
              },
            },
          },
        },
      },
    });
  });

  it("documents the exact job filter for the gross finance split", () => {
    const report = operation("job_commission_report");
    expect(report.description).toMatch(/Requires finance\.gross\.read/);
    expect(report.responses["403"]).toBeDefined();
    expect(
      input("job_commission_report").safeParse({ p_job_id: id }).success,
    ).toBe(true);
    expect(
      input("job_commission_report").safeParse({ p_job_id: null }).success,
    ).toBe(false);
  });

  it("documents bounded internal course price RPC payloads and private lookup transport", () => {
    const read = operation("internal_course_price");
    const save = operation("save_internal_course_prices");
    const saveInput = input("save_internal_course_prices");
    const valid = {
      p_prices: [
        { job_id: id, amount: 1250.5, expected: null },
        {
          job_id: "8b56bc49-8e74-49af-804a-8d6905b99c26",
          amount: 1000000,
          expected: 900,
        },
      ],
    };

    expect(read).toMatchObject({
      summary: "Read the agreed price for an internal course",
      requestBody: {
        content: {
          "application/json": {
            schema: {
              required: ["p_job_id"],
              properties: { p_job_id: { type: "string", format: "uuid" } },
            },
          },
        },
      },
      responses: {
        "200": {
          content: {
            "application/json": {
              schema: {
                anyOf: [
                  {
                    type: "object",
                    properties: {
                      amount: { type: ["number", "null"], multipleOf: 0.01 },
                      currency: { type: "string", enum: expect.any(Array) },
                    },
                  },
                  { type: "null" },
                ],
              },
            },
          },
        },
      },
    });
    expect(save.description).toMatch(/1 to 120 entries with distinct job IDs/);
    const hourly = {
      mode: "per_hour",
      rate: 80,
      breaks: [{ index: 0, start: "11:00", end: "11:15" }],
    };
    const withRate = (calculation: unknown) =>
      saveInput.safeParse({ p_prices: [{ ...valid.p_prices[0], calculation }] })
        .success;
    expect(withRate(hourly)).toBe(true);
    expect(
      withRate({ ...hourly, mode: "per_teaching_unit", max_units: 6 }),
    ).toBe(true);
    expect(
      withRate({
        ...hourly,
        breaks: [{ index: 0, start: "25:00", end: "11:00" }],
      }),
    ).toBe(false);
    expect(
      withRate({ mode: "per_teaching_unit", rate: 80, max_units: 0 }),
    ).toBe(false);
    expect(save.responses["409"].description).toMatch(/SQLSTATE PT409/);
    expect(save.responses["200"].content).toMatchObject({
      "application/json": {
        schema: { type: ["integer", "null"], minimum: 0, maximum: 120 },
      },
    });
    expect(saveInput.safeParse(valid).success).toBe(true);
    expect(saveInput.safeParse({ p_prices: [] }).success).toBe(false);
    expect(
      saveInput.safeParse({
        p_prices: Array.from({ length: 121 }, (_, index) => ({
          ...valid.p_prices[0],
          job_id: `00000000-0000-4000-8000-${String(index).padStart(12, "0")}`,
        })),
      }).success,
    ).toBe(false);
    expect(
      saveInput.safeParse({
        p_prices: [{ ...valid.p_prices[0], amount: 1000000.01 }],
      }).success,
    ).toBe(false);
    expect(
      saveInput.safeParse({
        p_prices: [{ ...valid.p_prices[0], unexpected: true }],
      }).success,
    ).toBe(false);

    for (const includeNonInteractive of [true, false]) {
      const { paths } = portalOpenApi(backend, includeNonInteractive);
      expect(paths[path("internal_course_price")]).not.toHaveProperty("get");
      expect(paths[path("internal_course_price")]).toMatchObject({
        post: {
          "x-portal-request-body-only": expect.stringContaining(
            "job ID belongs in the POST body",
          ),
        },
      });
      expect(paths[path("save_internal_course_prices")]).not.toHaveProperty(
        "get",
      );
    }
  });

  it("publishes staff lecturer reporting with inclusive dates, original-currency decimals and protected amounts", () => {
    const accounts = operation("staff_lecturer_finance_accounts");
    const report = operation("staff_lecturer_finance_report");
    expect(accounts.description).toMatch(
      /Internal administrator or management account with finance.manage/,
    );
    expect(input("staff_lecturer_finance_accounts").safeParse({}).success).toBe(
      true,
    );
    expect(
      input("staff_lecturer_finance_accounts").safeParse({
        p_search: "a".repeat(101),
      }).success,
    ).toBe(false);
    expect(report.description).toMatch(
      /inclusive range.*viewer’s profile time zone/,
    );
    expect(report.description).toContain(
      "Recorded gross and platform figures require finance.gross.read and use the original revenue ledger",
    );
    expect(
      input("staff_lecturer_finance_report").safeParse({
        p_lecturer_id: id,
        p_from: "2027-01-01",
        p_until: "2027-01-01",
      }).success,
    ).toBe(true);
    expect(report.responses["403"].description).toContain("SQLSTATE 42501");
    expect(report.responses["200"].content).toMatchObject({
      "application/json": {
        schema: {
          properties: {
            totals: {
              properties: {
                currencies: {
                  items: {
                    properties: {
                      confirmed_fee: { type: "string" },
                      gross: {
                        anyOf: expect.arrayContaining([{ type: "null" }]),
                      },
                    },
                  },
                },
              },
            },
          },
        },
      },
    });
  });

  it("keeps lecturer names and finance filters in POST bodies in both internal documents", () => {
    for (const includeNonInteractive of [true, false]) {
      const { paths } = portalOpenApi(backend, includeNonInteractive);
      for (const name of [
        "staff_lecturer_finance_accounts",
        "staff_lecturer_finance_report",
        "staff_lecturer_finance_assignments",
      ]) {
        expect(paths[path(name)]).toMatchObject({
          post: {
            "x-portal-request-body-only": expect.stringContaining(
              "out of URLs and access logs",
            ),
          },
        });
        expect(paths[path(name)]).not.toHaveProperty("get");
        expect(paths[`/functions/v1/portal-api/v1/${name}`]).toBeUndefined();
      }
    }
  });

  it("publishes assignment case paging as a private POST without full snapshots in the response", () => {
    const { paths } = portalOpenApi(backend, true);
    const route = path("assignment_change_cases_page");
    expect(paths[route]).not.toHaveProperty("get");
    expect(
      paths["/functions/v1/portal-api/v1/assignment_change_cases_page"],
    ).toBeUndefined();
    expect(paths[route]).toMatchObject({
      post: {
        "x-portal-request-body-only": expect.stringContaining("out of URLs"),
        requestBody: {
          content: {
            "application/json": {
              schema: {
                required: ["p_history"],
                properties: {
                  p_history: { type: ["boolean", "null"] },
                  p_job_id: { format: "uuid" },
                  p_claim_id: { format: "uuid" },
                },
              },
            },
          },
        },
        responses: {
          "200": {
            content: {
              "application/json": {
                schema: {
                  properties: {
                    items: {
                      maxItems: 40,
                      items: {
                        properties: {
                          original: {
                            required: ["job_id", "title", "time_zone"],
                          },
                        },
                      },
                    },
                    next_cursor: { anyOf: expect.any(Array) },
                  },
                },
              },
            },
          },
        },
      },
    });
  });

  it("keeps finance snapshot selections in optional JSON bodies", () => {
    const claim = "9f4b24cf-3eed-452b-ac2f-d5bfa2a0817a";
    expect(input("finance_earnings_snapshot").safeParse({}).success).toBe(true);
    expect(
      input("finance_earnings_snapshot").safeParse({
        p_all: true,
        p_claim_id: claim,
      }).success,
    ).toBe(true);
    expect(
      input("commission_report_snapshot").safeParse({
        p_organisation_id: claim,
      }).success,
    ).toBe(true);
    for (const name of [
      "finance_earnings_snapshot",
      "commission_report_snapshot",
    ]) {
      expect(internal.paths[path(name)]).not.toHaveProperty("get");
      expect(operation(name).responses).toHaveProperty("405");
    }
  });

  it("documents the named lecturer assignments, exact amounts, and paired page cursor", () => {
    const name = "staff_lecturer_finance_assignments";
    const first = {
      p_lecturer_id: id,
      p_from: "2027-01-01",
      p_until: "2027-12-31",
    };
    const cursor = {
      p_after_at: "2027-01-03T08:00:00+00:00",
      p_after_claim_id: id,
    };
    const assignments = operation(name);
    expect(input(name).safeParse(first).success).toBe(true);
    expect(input(name).safeParse({ ...first, ...cursor }).success).toBe(true);
    expect(
      input(name).safeParse({ ...first, p_after_at: "not a timestamp" })
        .success,
    ).toBe(false);
    expect(assignments.description).toMatch(
      /finance.gross.read.*job ID is null/,
    );
    expect(assignments.description).toContain(
      "The platform share uses the latest accepted financial amendment or the original ledger",
    );
    expect(assignments.responses["403"].description).toContain(
      "SQLSTATE 42501",
    );
    expect(assignments.responses["200"].content).toMatchObject({
      "application/json": {
        schema: {
          properties: {
            items: {
              maxItems: 60,
              items: {
                properties: {
                  title: { type: "string" },
                  job_id: { anyOf: expect.arrayContaining([{ type: "null" }]) },
                  state: { enum: ["upcoming", "in_progress", "completed"] },
                  confirmed_fee: { type: "string" },
                  fee_in_period: { type: "boolean" },
                  gross: { anyOf: expect.arrayContaining([{ type: "null" }]) },
                },
              },
            },
            summary: { anyOf: expect.arrayContaining([{ type: "null" }]) },
            next_cursor: { anyOf: expect.arrayContaining([{ type: "null" }]) },
          },
        },
      },
    });
  });

  it("documents an actor-scoped block review and keeps the full package out of GET", () => {
    const alias = "/functions/v1/portal-api/v1/";
    expect(
      internal.paths[`${alias}preview_training_block_import`],
    ).toBeUndefined();
    for (const name of [
      "list_training_block_imports",
      "list_training_block_offers",
      "training_block_internal_schedule",
      "training_block_review",
    ]) {
      expect(internal.paths[`${alias}${name}`]).toHaveProperty("get");
    }
    expect(
      input("list_training_block_offers").safeParse({ p_job_ids: [id] })
        .success,
    ).toBe(true);
    expect(
      input("list_training_block_offers").safeParse({
        p_job_ids: Array(101).fill(id),
      }).success,
    ).toBe(false);
    const result = operation("training_block_review").responses["200"].content;
    expect(result).toMatchObject({
      "application/json": {
        schema: {
          anyOf: [
            {
              properties: {
                management: { const: true },
                customer_fee_cents: { type: ["integer", "null"] },
              },
            },
            {
              properties: { management: { const: false } },
              additionalProperties: false,
            },
            { type: "null" },
          ],
        },
      },
    });
    expect(result).not.toMatchObject({
      "application/json": {
        schema: {
          anyOf: [
            expect.anything(),
            { properties: { customer_fee_cents: expect.anything() } },
            expect.anything(),
          ],
        },
      },
    });
  });

  it("publishes the reviewed role request, receipt and conflict response", () => {
    const schema = input("set_account_roles_checked");
    const request = { p_user_id: id, p_roles: ["lecturer"] };
    expect(schema.safeParse(request).success).toBe(false);
    expect(schema.safeParse({ ...request, p_expected_roles: [] }).success).toBe(
      true,
    );
    expect(
      schema.safeParse({ ...request, p_expected_roles: ["guest"] }).success,
    ).toBe(true);
    const { responses } = operation("set_account_roles_checked");
    expect(responses["200"]?.content).toMatchObject({
      "application/json": { schema: { required: ["id", "roles"] } },
    });
    expect(responses["409"]?.description).toContain(
      "roles changed after review",
    );
  });

  it("documents scoped and legacy wiki template calls", () => {
    const page = { p_page_id: id };
    const scoped = { ...page, p_organisation_id: id };
    const choices = input("wiki_course_template_choices");
    expect(choices.safeParse(scoped).success).toBe(true);
    expect(
      choices.safeParse({ ...page, p_organisation_id: null }).success,
    ).toBe(true);
    expect(choices.safeParse(page).success).toBe(false);

    const references = input("wiki_course_templates");
    expect(references.safeParse(page).success).toBe(true);
    expect(references.safeParse(scoped).success).toBe(true);

    const edit = input("manage_wiki_course_template");
    const draft = { p_revision: 1, p_template_id: id, p_remove: false };
    expect(edit.safeParse({ ...draft, ...page }).success).toBe(true);
    expect(edit.safeParse({ ...draft, ...scoped }).success).toBe(true);
    expect(
      edit.safeParse({ ...draft, ...page, p_organisation_id: "no" }).success,
    ).toBe(false);
  });

  it("keeps actual assignment constraints and response states visible", () => {
    expect(internal.paths).not.toHaveProperty(path("set_job_capacity"));
    expect(
      operation("cancel_client_request").responses["204"].content,
    ).toBeUndefined();
    const publish = input("publish_client_request");
    expect(publish.safeParse({ p_request_id: id }).success).toBe(true);
    expect(
      publish.safeParse({ p_request_id: id, p_platform_percent: 25 }).success,
    ).toBe(true);
    expect(
      publish.safeParse({ p_request_id: id, p_platform_percent: 25.125 })
        .success,
    ).toBe(false);
  });

  it("documents exact per-day platform pricing separately from a percentage", () => {
    const name = "set_job_commission_daily";
    const schema = input(name);
    const offerPrice = {
      p_job_id: id,
      p_gross_amount: 40,
      p_gross_total_amount: 960,
    };
    const dailyPrice = (amount: number) => ({
      ...offerPrice,
      p_platform_share_per_teaching_day: amount,
    });
    expect(schema.safeParse(offerPrice).success).toBe(false);
    expect(schema.safeParse(dailyPrice(17.33)).success).toBe(true);
    expect(schema.safeParse(dailyPrice(0)).success).toBe(true);
    expect(schema.safeParse(dailyPrice(-0.01)).success).toBe(false);
    expect(schema.safeParse(dailyPrice(17.333)).success).toBe(false);
    expect(
      schema.safeParse({ ...dailyPrice(17.33), p_platform_percent: 50 })
        .success,
    ).toBe(false);

    const { responses, description } = operation(name);
    expect(description).toContain("Sessions on the same local date count once");
    expect(responses["204"].content).toBeUndefined();
    expect(responses["400"].description).toContain("teaching days");
    expect(responses["403"].description).toContain("Current pricing authority");
  });

  it("documents the versioned course-content payloads and participant boundary", () => {
    const studio = input("course_content_studio");
    expect(studio.safeParse({ p_run_id: id }).success).toBe(true);
    expect(operation("course_content_studio").description).toContain(
      "draft content and revision history are omitted",
    );

    const action = input("course_content_action");
    const saveDraft = action.safeParse({
      p_run_id: id,
      p_action: "save_draft",
      p_payload: {
        content: { modules: [] },
        published_version: 0,
        draft_version: 0,
      },
    });
    expect(saveDraft.success, JSON.stringify(saveDraft)).toBe(true);
    const lessonBlockDraft = (kind: string) => ({
      p_run_id: id,
      p_action: "save_draft",
      p_payload: {
        published_version: 0,
        draft_version: 0,
        content: {
          modules: [
            {
              id,
              title: "Fictional module",
              description: "",
              lessons: [
                {
                  id,
                  title: "Fictional lesson",
                  objectives: "",
                  duration_minutes: 10,
                  body: { type: "doc", content: [] },
                  blocks: [
                    {
                      id,
                      kind,
                      title: "Review",
                      text: "What changed?",
                      answer: "The lesson was versioned.",
                    },
                  ],
                },
              ],
            },
          ],
        },
      },
    });
    expect(action.safeParse(lessonBlockDraft("practice")).success).toBe(true);
    expect(action.safeParse(lessonBlockDraft("note")).success).toBe(false);
    expect(
      action.safeParse({
        p_run_id: id,
        p_action: "migrate",
        p_payload: { user_id: id, target_version: 1 },
      }).success,
    ).toBe(true);
    expect(
      action.safeParse({
        p_run_id: id,
        p_action: "publish",
        p_payload: { published_version: 1 },
      }).success,
    ).toBe(false);
    expect(
      operation("course_content_action").responses["409"].description,
    ).toContain("PT409");
  });

  it("requires the contract registration request ID even with a legacy SQL default", () => {
    const registration = input("register_executed_contract");
    const document = {
      p_user_id: id,
      p_title: "Fictional signed agreement",
      p_document_version_id: id,
      p_effective_from: "2030-05-06T10:00:00Z",
      p_expires_at: null,
    };
    expect(registration.safeParse(document).success).toBe(false);
    expect(
      registration.safeParse({ ...document, p_client_id: id }).success,
    ).toBe(true);
  });

  it("keeps internal commerce and activation routes out of Academy documents", () => {
    for (const edition of [
      "customer-managed",
      "customer-self-hosted",
    ] as const) {
      const academy = portalOpenApi(backend, true, {
        ...internalInstallationBrand,
        edition,
        installationId: id,
      });
      for (const name of [
        "publish_client_request",
        "set_job_commission",
        "register_executed_contract",
        "organisation_contracts",
        "review_organisation_contract",
        "set_user_active",
      ]) {
        expect(academy.paths).not.toHaveProperty(path(name));
      }
    }
  });
});
