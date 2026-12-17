// @vitest-environment node
import { readMigrationText } from "../../../scripts/testing/migration-files.mjs";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { z } from "zod";
import { internalInstallationBrand } from "../../lib/installation-brand";
import {
  courseJsonExample,
  courseJsonExportResponseSchema,
  courseJsonImportPayloadSchema,
  courseJsonImportReceiptSchema,
} from "../operations/course-json-package";
import { portalOpenApi } from "./contract";
import { isDocumentedRequest } from "./test/internal-explorer";

const cargoBin = join(homedir(), ".cargo", "bin");
if (
  existsSync(cargoBin) &&
  !(process.env.PATH ?? "")
    .split(delimiter)
    .some((entry) => entry.toLowerCase() === cargoBin.toLowerCase())
) {
  process.env.PATH = [cargoBin, process.env.PATH]
    .filter(Boolean)
    .join(delimiter);
}

const backend = "https://portal.example.invalid";
const paths = portalOpenApi(backend, false).paths as Record<
  string,
  {
    get?: unknown;
    post: {
      requestBody: { content: Record<string, { schema: unknown }> };
      responses: Record<string, unknown>;
    };
  }
>;
const requestSchema = (path: string) =>
  paths[path].post.requestBody.content["application/json"].schema as {
    required: string[];
    properties: { kind: { enum: string[] } };
    oneOf: {
      properties: {
        p_action: { const: string };
        p_payload: { required: string[] };
      };
    }[];
  };
const source = (path: string) =>
  readFileSync(resolve(process.cwd(), path), "utf8");

describe("downloadable domain contracts", () => {
  it("replaces PostgreSQL JSONB transport placeholders with domain schemas", () => {
    const usesJsonbPlaceholder = (value: unknown): boolean =>
      typeof value === "object" &&
      value !== null &&
      (("x-postgresql-type" in value &&
        value["x-postgresql-type"] === "jsonb") ||
        Object.values(value).some(usesJsonbPlaceholder));
    for (const edition of [
      "internal",
      "customer-managed",
      "customer-self-hosted",
    ] as const) {
      const document =
        edition === "internal"
          ? portalOpenApi(backend, true)
          : portalOpenApi(backend, true, {
              ...internalInstallationBrand,
              edition,
              installationId: "90000000-0000-4000-8000-000000000000",
            });
      expect(
        Object.entries(document.paths)
          .filter(([, operations]) => usesJsonbPlaceholder(operations))
          .map(([path]) => path),
        edition,
      ).toEqual([]);
    }
  });

  it("documents reviewed internal contact reassignment and requires explicit clearance", () => {
    const route = "/rest/v1/rpc/reassign_organisation_contact";
    const command = z.fromJSONSchema(
      requestSchema(route) as Parameters<typeof z.fromJSONSchema>[0],
    );
    const plan = "90000000-0000-4000-8000-000000000001";
    const contact = "90000000-0000-4000-8000-000000000002";
    expect(command.safeParse({ p_plan_id: plan }).success).toBe(false);
    expect(
      command.safeParse({ p_plan_id: plan, p_replacement_id: null }).success,
    ).toBe(true);
    expect(
      command.safeParse({ p_plan_id: plan, p_replacement_id: contact }).success,
    ).toBe(true);
    expect(
      command.safeParse({ p_plan_id: plan, p_replacement_id: "invalid" })
        .success,
    ).toBe(false);
    expect(portalOpenApi(backend, true).paths[route]).toMatchObject({
      post: {
        description: expect.stringContaining("organisations.manage"),
        responses: {
          "200": {
            content: {
              "application/json": {
                schema: {
                  required: ["course_count", "company_default_count"],
                  properties: {
                    course_count: { type: "integer", minimum: 0 },
                    company_default_count: { type: "integer", minimum: 0 },
                  },
                  additionalProperties: false,
                },
              },
            },
          },
        },
      },
    });
    expect(
      portalOpenApi(backend, true, {
        ...internalInstallationBrand,
        edition: "customer-managed",
        installationId: "90000000-0000-4000-8000-000000000003",
      }).paths,
    ).not.toHaveProperty(route);
  });

  it("documents company account organisation creation only in the internal portal", () => {
    const path = "/rest/v1/rpc/create_account_organisation";
    for (const includeNonInteractive of [false, true]) {
      const operation = portalOpenApi(backend, includeNonInteractive).paths[
        path
      ];
      expect(operation).toMatchObject({
        post: {
          operationId: "createAccountOrganisation",
          description: expect.stringContaining("organisations.manage"),
          requestBody: {
            content: {
              "application/json": {
                schema: {
                  properties: {
                    p_request_id: { type: "string", format: "uuid" },
                    p_name: { type: "string", minLength: 1, maxLength: 200 },
                  },
                  required: ["p_request_id", "p_name"],
                },
              },
            },
          },
          responses: {
            "200": {
              content: {
                "application/json": {
                  schema: { type: "string", format: "uuid" },
                },
              },
            },
          },
        },
      });
    }
    for (const edition of [
      "customer-managed",
      "customer-self-hosted",
    ] as const) {
      const document = portalOpenApi(backend, true, {
        ...internalInstallationBrand,
        edition,
        installationId: "90000000-0000-4000-8000-000000000000",
      });
      expect(document.paths).not.toHaveProperty(path);
    }
  });

  it("documents the legacy invitation without enabling mail from Swagger", () => {
    const path = "/functions/v1/invite-lecturer";
    const operation = portalOpenApi(backend, true).paths[path];
    expect(operation).toMatchObject({
      post: {
        requestBody: {
          content: {
            "application/json": {
              schema: { required: ["email", "idempotency_key"] },
            },
          },
        },
        responses: { "200": {}, "409": {}, "429": {}, "502": {}, "503": {} },
      },
    });
    expect(isDocumentedRequest(backend + path, "POST", backend)).toBe(false);
  });
});

describe("shared amendments and internal exceptional invoices", () => {
  it("documents the consent group on assignment changes and flags eligible candidates", () => {
    for (const [rpc, expected] of [
      [
        "assignment_changes",
        {
          shared_schedule_only: { type: "boolean" },
          shared_schedule: {
            anyOf: expect.arrayContaining([
              expect.objectContaining({
                properties: {
                  required: { type: "integer", minimum: 1, maximum: 20 },
                  accepted: { type: "integer", minimum: 0, maximum: 20 },
                  state: {
                    type: "string",
                    enum: ["awaiting_consent", "ready", "blocked", "applied"],
                  },
                },
              }),
            ]),
          },
        },
      ],
      ["changeable_assignments", { shared_schedule_only: { type: "boolean" } }],
    ]) {
      expect(paths["/rest/v1/rpc/" + rpc].post.responses["200"]).toMatchObject({
        content: {
          "application/json": { schema: { items: { properties: expected } } },
        },
      });
    }
  });

  it("exposes an internal approval and a separate submission bound to a clean invoice file", () => {
    const approval = "/rest/v1/rpc/approve_invoice_exception";
    const submission = "/rest/v1/rpc/submit_exception_invoice";
    expect(requestSchema(approval)).toMatchObject({
      additionalProperties: false,
      required: [
        "p_request_id",
        "p_contract_id",
        "p_amount",
        "p_due_on",
        "p_note",
      ],
      properties: {
        p_due_on: { format: "date" },
        p_amount: { minimum: 0.01, multipleOf: 0.01 },
      },
    });
    expect(requestSchema(submission)).toMatchObject({
      additionalProperties: false,
      required: [
        "p_exception_id",
        "p_number",
        "p_document_version_id",
        "p_issued_on",
        "p_client_id",
      ],
    });
    expect(
      paths["/rest/v1/rpc/revoke_invoice_exception"].post.responses,
    ).toHaveProperty("204");
    expect(
      paths["/rest/v1/rpc/my_invoice_exceptions"].post.responses["200"],
    ).toMatchObject({
      content: {
        "application/json": {
          schema: {
            items: {
              additionalProperties: false,
              properties: {
                due_on: { format: "date" },
                currency: { enum: ["EUR", "AUD", "USD", "CHF"] },
              },
            },
          },
        },
      },
    });
  });
});

describe("contractual invoice series", () => {
  const prefix = "/rest/v1/rpc/";
  it("documents review before submission and the exact credited payment identities", () => {
    expect(
      requestSchema(prefix + "approve_invoice_series_entry"),
    ).toMatchObject({
      additionalProperties: false,
      required: [
        "p_claim_id",
        "p_contract_id",
        "p_kind",
        "p_amount",
        "p_due_on",
        "p_note",
        "p_client_id",
      ],
      properties: {
        p_kind: { enum: ["interim", "final"] },
        p_amount: { exclusiveMinimum: 0, multipleOf: 0.01 },
      },
    });
    expect(
      requestSchema(prefix + "submit_invoice_series_entry").required,
    ).toEqual([
      "p_approval_id",
      "p_number",
      "p_document_version_id",
      "p_issued_on",
      "p_client_id",
    ]);
    expect(
      paths[prefix + "invoice_series_records"].post.responses["200"],
    ).toMatchObject({
      content: {
        "application/json": {
          schema: {
            items: {
              additionalProperties: false,
              properties: {
                gross_amount: { type: "number" },
                credit_amount: { type: "number" },
                amount: { minimum: 0 },
                credits: {
                  items: {
                    required: [
                      "payment_id",
                      "invoice_id",
                      "invoice_number",
                      "amount",
                      "paid_at",
                    ],
                  },
                },
              },
            },
          },
        },
      },
    });
    expect(
      paths[prefix + "revoke_invoice_series_entry"].post.responses,
    ).toHaveProperty("204");
  });

  it("documents the reviewed correction, acknowledgement and actual repayment evidence", () => {
    expect(
      requestSchema(prefix + "propose_invoice_series_correction"),
    ).toMatchObject({
      additionalProperties: false,
      required: [
        "p_claim_id",
        "p_contract_id",
        "p_reviewed_total",
        "p_due_on",
        "p_note",
        "p_client_id",
      ],
      properties: {
        p_reviewed_total: { minimum: 0, multipleOf: 0.01 },
        p_due_on: { format: "date" },
      },
    });
    expect(
      requestSchema(prefix + "record_invoice_series_repayment"),
    ).toMatchObject({
      required: [
        "p_correction_id",
        "p_amount",
        "p_received_on",
        "p_reference",
        "p_client_id",
      ],
      properties: {
        p_amount: { exclusiveMinimum: 0, multipleOf: 0.01 },
        p_received_on: { format: "date" },
      },
    });
    expect(
      paths[prefix + "invoice_series_corrections"].post.responses["200"],
    ).toMatchObject({
      content: {
        "application/json": {
          schema: {
            properties: {
              entries: {
                items: {
                  properties: {
                    balance: { exclusiveMaximum: 0 },
                    repayments: {
                      items: {
                        properties: { received_on: { format: "date" } },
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
    for (const action of [
      "acknowledge_invoice_series_correction",
      "dispute_invoice_series_correction",
      "withdraw_invoice_series_correction",
      "void_invoice_series_repayment",
    ]) {
      expect(paths[prefix + action].post.responses).toHaveProperty("204");
    }
  });
});

describe("installation and integration credential contracts", () => {
  it("describes the public internal bootstrap without a bearer token", () => {
    const bootstrap = portalOpenApi(backend, false).paths[
      "/rest/v1/rpc/installation_capabilities"
    ];
    for (const method of ["get", "post"]) {
      expect(bootstrap[method]).toMatchObject({
        security: [{ publicApiKey: [] }],
        responses: {
          "200": {
            content: {
              "application/json": {
                schema: {
                  additionalProperties: false,
                  properties: {
                    edition: { const: "internal" },
                    licence_status: { const: "not-required" },
                  },
                },
              },
            },
          },
        },
      });
    }
  });

  it.each(["internal", "customer-self-hosted", "customer-managed"] as const)(
    "resolves the security scheme on every %s published operation",
    (edition) => {
      for (const includeNonInteractive of [false, true]) {
        const catalogue = portalOpenApi(backend, includeNonInteractive, {
          ...internalInstallationBrand,
          edition,
        });
        const schemes = catalogue.components.securitySchemes;
        for (const [path, methods] of Object.entries(catalogue.paths)) {
          for (const method of Object.values(methods)) {
            const { security = [] } = method as {
              security?: Record<string, string[]>[];
            };
            for (const entry of security) {
              for (const name of Object.keys(entry)) {
                expect(schemes, path).toHaveProperty(name);
              }
            }
          }
        }
      }
    },
  );

  it("describes both internal mail transports while keeping secret-bearing operations download-only", () => {
    const read = "/rest/v1/rpc/get_mail_configuration";
    const save = "/rest/v1/rpc/save_mail_configuration";
    const test = "/functions/v1/mail-admin";
    const { paths: download } = portalOpenApi(backend);
    expect(paths[read].post.responses["200"]).toMatchObject({
      content: {
        "application/json": {
          schema: {
            additionalProperties: false,
            properties: {
              smtp: { additionalProperties: false },
              imap: { additionalProperties: false },
            },
          },
        },
      },
    });
    expect(download[save].post).toHaveProperty(
      "requestBody.content.application/json.schema.properties.p_imap.anyOf",
    );
    expect(download[test].post).toHaveProperty(
      "requestBody.content.application/json.schema.anyOf",
      [
        expect.objectContaining({
          additionalProperties: false,
          properties: { protocol: { type: "string", enum: ["smtp", "imap"] } },
          required: ["protocol"],
        }),
        expect.objectContaining({
          additionalProperties: false,
          properties: {
            protocol: { type: "string", const: "smtp" },
            send_to_self: { type: "boolean", const: true },
          },
          required: ["protocol", "send_to_self"],
        }),
      ],
    );
    expect(paths[save]).toBeUndefined();
    expect(paths[test]).toBeUndefined();
  });

  it("keeps one-time credentials in the download and exposes a closed list projection", () => {
    const prefix = "/rest/v1/rpc/";
    const issue = prefix + "issue_company_integration_key";
    const list = prefix + "company_integration_keys";
    const revoke = prefix + "revoke_company_integration_key";
    const download = portalOpenApi(backend, true).paths;
    expect(paths).not.toHaveProperty(issue);
    expect(download[issue].post).toMatchObject({
      responses: {
        "200": {
          content: {
            "application/json": {
              schema: {
                required: ["id", "version", "credential"],
                properties: { credential: { format: "password" } },
              },
            },
          },
        },
        "409": { description: expect.stringContaining("Read the list again") },
      },
    });
    expect(paths[list].post.responses["200"]).toMatchObject({
      content: {
        "application/json": {
          schema: {
            maxItems: 100,
            items: {
              additionalProperties: false,
              required: [
                "id",
                "label",
                "created_at",
                "expires_at",
                "revoked_at",
                "version",
                "last_used_at",
                "scope",
              ],
            },
          },
        },
      },
    });
    expect(paths[revoke].post.responses).toMatchObject({
      "204": { description: expect.any(String) },
      "409": { description: expect.stringContaining("Read the list again") },
    });
  });
});

describe("internal publication and discussion contracts", () => {
  it("enforces the complete draft and versioned publication command shapes", () => {
    const command = z.fromJSONSchema(
      requestSchema(
        "/rest/v1/rpc/manage_announcement",
      ) as z.core.JSONSchema.JSONSchema,
    );
    const id = "c23c5015-398f-4d6a-9dd2-f7bb1d8b27ca";
    const draft = {
      p_id: null,
      p_expected_version: 0,
      p_request_id: id,
      p_action: "save",
      p_payload: {
        title_de: "Fiktiv",
        title_en: "Fictional",
        body_de: "Fiktive Mitteilung",
        body_en: "Fictional announcement",
        starts_at: "2040-04-30T10:00:00Z",
        ends_at: "2040-05-01T10:00:00Z",
        time_zone: "UTC",
        important: false,
        audience_roles: ["lecturer"],
      },
    };
    expect(command.safeParse(draft).success).toBe(true);
    expect(command.safeParse({ ...draft, p_expected_version: 2 }).success).toBe(
      false,
    );
    expect(
      command.safeParse({
        ...draft,
        p_payload: {
          ...draft.p_payload,
          audience_roles: ["lecturer", "lecturer"],
        },
      }).success,
    ).toBe(false);
    const publish = {
      p_id: id,
      p_expected_version: 1,
      p_request_id: id,
      p_action: "publish",
    };
    expect(command.safeParse(publish).success).toBe(true);
    expect(
      command.safeParse({ ...publish, p_payload: draft.p_payload }).success,
    ).toBe(false);
  });
});

describe("private calendar contracts", () => {
  it("describes bounded private import and actor-owned export", () => {
    const prefix = "/rest/v1/rpc/";
    expect(requestSchema(prefix + "export_my_calendar")).toMatchObject({
      required: ["p_from", "p_until"],
    });
    expect(
      paths[prefix + "export_my_calendar"].post.responses["500"],
    ).toMatchObject({
      description: expect.stringContaining("54000"),
    });
    expect(requestSchema(prefix + "import_my_calendar")).toMatchObject({
      properties: { p_events: { minItems: 1, maxItems: 500 } },
    });
    expect(
      paths[prefix + "export_my_calendar"].post.responses["200"],
    ).toMatchObject({
      content: {
        "application/json": {
          schema: {
            maxItems: 500,
            items: {
              additionalProperties: false,
              required: [
                "id",
                "kind",
                "title",
                "starts_at",
                "ends_at",
                "time_zone",
              ],
            },
          },
        },
      },
    });
  });

  it("keeps a private feed and token issuance out of the interactive explorer", () => {
    const feed = "/functions/v1/calendar-feed";
    const subscription = "/rest/v1/rpc/save_calendar_subscription";
    for (const path of [feed, subscription])
      expect(paths).not.toHaveProperty(path);
    const download = portalOpenApi(backend, true).paths;
    expect(download[feed].get).toMatchObject({
      security: [],
      parameters: [
        {
          name: "token",
          in: "query",
          required: true,
          schema: { format: "password" },
        },
      ],
    });
    expect(download[subscription].post).toMatchObject({
      requestBody: {
        content: {
          "application/json": {
            schema: {
              properties: { p_token: { format: "password" } },
            },
          },
        },
      },
      responses: { "409": { description: expect.any(String) } },
    });
  });
});

describe("finance and operations contracts", () => {
  it.each([false, true])(
    "describes invoice submission, exception review and exact retries with download enabled: %s",
    (download) => {
      const document = portalOpenApi(backend, download);
      const submission = document.paths["/rest/v1/rpc/submit_invoice"].post;
      const review = document.paths["/rest/v1/rpc/request_invoice_review"].post;
      expect(submission).toMatchObject({
        description: expect.stringContaining("final scheduled session"),
        responses: {
          "400": {
            description: expect.stringContaining("invoice_review_required"),
          },
          "403": {
            description: expect.stringContaining("exact clean invoice PDF"),
          },
          "409": { description: expect.stringContaining("active invoice") },
        },
      });
      expect(review).toMatchObject({
        description: expect.stringContaining("without creating an invoice"),
      });

      const request = (operation: unknown) => {
        const { requestBody } = operation as {
          requestBody: {
            content: {
              "application/json": {
                schema: Parameters<typeof z.fromJSONSchema>[0];
              };
            };
          };
        };
        return requestBody.content["application/json"].schema;
      };
      const id = "ca6a3930-ea90-4dc3-998b-52f767c37a55";
      const args = {
        p_number: "Fictional statement 01",
        p_claim_ids: [id],
        p_document_version_id: id,
        p_issued_on: "2026-11-21",
        p_client_id: id,
      };
      expect(request(submission)).toMatchObject({
        properties: {
          p_claim_ids: { minItems: 1, maxItems: 50, uniqueItems: true },
          p_due_on: {
            description: expect.stringContaining("30 calendar days"),
          },
        },
      });
      const parseInvoice = z.fromJSONSchema(request(submission));
      expect(parseInvoice.safeParse(args).success).toBe(true);
      expect(parseInvoice.safeParse({ ...args, p_due_on: null }).success).toBe(
        true,
      );
      expect(
        parseInvoice.safeParse({ ...args, p_due_on: "2026-12-21" }).success,
      ).toBe(true);
      expect(parseInvoice.safeParse({ ...args, p_claim_ids: [] }).success).toBe(
        false,
      );
      expect(
        parseInvoice.safeParse({ ...args, p_client_id: null }).success,
      ).toBe(false);
      expect(
        parseInvoice.safeParse({ ...args, p_issued_on: "2026-02-30" }).success,
      ).toBe(false);
      const parseReview = z.fromJSONSchema(request(review));
      expect(
        parseReview.safeParse({ p_claim_id: id, p_request_id: id }).success,
      ).toBe(true);
      expect(parseReview.safeParse({ p_claim_id: id }).success).toBe(false);
    },
  );

  it.each([false, true])(
    "publishes scoped forecast and review queues with download enabled: %s",
    (download) => {
      const document = portalOpenApi(backend, download);
      const forecast = document.paths["/rest/v1/rpc/finance_forecast"].post;
      const center = document.paths["/rest/v1/rpc/control_center"].post;

      for (const operation of [forecast, center]) {
        expect(operation).toMatchObject({
          description: expect.stringContaining("exclusive end date"),
          "x-luminovia-rest-gate": {
            postgresRole: "authenticated",
            operationalSession: true,
            participantSession: false,
            guestSession: false,
          },
          requestBody: {
            required: true,
            content: {
              "application/json": {
                schema: {
                  required: ["p_from", "p_until"],
                  additionalProperties: false,
                  properties: {
                    p_from: { type: "string", format: "date" },
                    p_until: { type: "string", format: "date" },
                  },
                },
              },
            },
          },
          responses: {
            "400": expect.any(Object),
            "403": expect.any(Object),
          },
        });
      }

      expect(forecast).toMatchObject({
        description: expect.stringContaining("finance.gross.read"),
        requestBody: {
          content: {
            "application/json": {
              schema: {
                properties: {
                  p_pipeline_probability: {
                    type: "number",
                    minimum: 0,
                    maximum: 1,
                    default: 0,
                  },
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
                  additionalProperties: false,
                  properties: {
                    payment_basis: {
                      const: "lecturer_invoice_payment_records",
                    },
                    months: {
                      type: "array",
                      items: {
                        additionalProperties: false,
                        properties: {
                          currency: { enum: ["EUR", "AUD", "USD", "CHF"] },
                          accepted_gross_known: {
                            type: ["number", "null"],
                          },
                          pipeline_cost_unknown_positions: {
                            type: "integer",
                            minimum: 0,
                          },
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
      expect(center).toMatchObject({
        description: expect.stringContaining("jobs.manage"),
        responses: {
          "200": {
            content: {
              "application/json": {
                schema: {
                  additionalProperties: false,
                  required: expect.arrayContaining([
                    "overdue_tasks",
                    "contracts_expiring",
                    "qualifications_expiring",
                    "preparation",
                    "quality",
                  ]),
                  properties: {
                    quality: {
                      type: "array",
                      items: {
                        additionalProperties: false,
                        properties: {
                          average_rating: {
                            type: ["number", "null"],
                          },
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
    },
  );
});

describe("offer allocation contracts", () => {
  it("accepts single-lecturer prices and rejects a second capacity slot", () => {
    const create = z.fromJSONSchema(
      requestSchema(
        "/rest/v1/rpc/create_capacity_job",
      ) as z.core.JSONSchema.JSONSchema,
    );
    const base = {
      title: "Fictional teaching offer",
      customer_name: "Fictional academy",
      delivery_type: "online",
      sessions: [
        { starts_at: "2040-02-01T10:00:00Z", ends_at: "2040-02-01T11:00:00Z" },
      ],
      terms: "Fictional reviewed terms",
      currency: "EUR",
      rate_unit: "fixed_total",
    };
    const args = {
      p_request_id: "c23c5015-398f-4d6a-9dd2-f7bb1d8b27ca",
      p_capacity: 1,
    };
    expect(
      create.safeParse({
        ...args,
        p_payload: { ...base, amount: 0, total_amount: 0 },
      }).success,
    ).toBe(true);
    expect(
      create.safeParse({
        ...args,
        p_payload: { ...base, gross_amount: 10, gross_total_amount: 10 },
      }).success,
    ).toBe(true);
    expect(
      create.safeParse({
        ...args,
        p_payload: { ...base, gross_amount: 10, total_amount: 10 },
      }).success,
    ).toBe(false);
    expect(
      create.safeParse({
        ...args,
        p_capacity: 2,
        p_payload: { ...base, gross_amount: 10, gross_total_amount: 10 },
      }).success,
    ).toBe(false);
  });
});

describe("portable course and job JSON transfer", () => {
  const exportPath = "/rest/v1/rpc/course_json_export";
  const importPath = "/rest/v1/rpc/import_course_json";

  it("documents exactly one source, budget and material flags and an optional assignee", () => {
    const schema = z.fromJSONSchema(
      requestSchema(exportPath) as Parameters<typeof z.fromJSONSchema>[0],
    );
    const selectors = ["p_template_id", "p_run_id", "p_job_id"];
    const id = "90000000-0000-4000-8000-000000000001";
    const options = { p_include_budget: true, p_include_materials: true };
    for (const selector of selectors) {
      const request = Object.fromEntries(
        selectors.map((key) => [key, key === selector ? id : null]),
      );
      expect(
        schema.safeParse({ ...request, ...options, p_include_assignee: false })
          .success,
      ).toBe(true);
      expect(schema.safeParse({ ...request, ...options }).success).toBe(true);
      expect(schema.safeParse(request).success).toBe(false);
      expect(schema.safeParse({ [selector]: id, ...options }).success).toBe(
        false,
      );
    }
    const job = {
      p_template_id: null,
      p_run_id: null,
      p_job_id: id,
      ...options,
    };
    expect(schema.safeParse({ ...job, p_include_assignee: true }).success).toBe(
      true,
    );
    expect(
      schema.safeParse({ ...job, p_include_assignee: "true" }).success,
    ).toBe(false);
    expect(requestSchema(exportPath).oneOf).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          required: [...selectors, ...Object.keys(options)],
          properties: expect.objectContaining({
            p_include_assignee: expect.objectContaining({
              type: "boolean",
              default: false,
            }),
          }),
        }),
      ]),
    );
    expect(schema.safeParse({}).success).toBe(false);
    expect(schema.safeParse({ ...job, p_run_id: id }).success).toBe(false);
    expect(paths[exportPath].post.responses["200"]).toMatchObject({
      content: {
        "application/json": {
          schema: z.toJSONSchema(courseJsonExportResponseSchema),
        },
      },
    });
    expect(paths[exportPath].get).toMatchObject({
      parameters: expect.arrayContaining(
        selectors.map((name) => ({
          in: "query",
          name,
          schema: { type: "string", format: "uuid" },
        })),
      ),
      responses: { "200": paths[exportPath].post.responses["200"] },
    });
  });

  it("keeps destination account IDs out of portable exports and accepts them in staff imports", () => {
    const { course, run } = courseJsonExample("course");
    const portable = {
      format: "luminovia.course",
      version: 1,
      course,
      run,
      offer: {
        linked_course: true,
        audience: "company",
        terms: "Fictional teaching assignment.",
        assignee: { display_name: "Example Lecturer" },
      },
    };
    const reviewed = {
      ...portable,
      offer: {
        ...portable.offer,
        assignee: {
          ...portable.offer.assignee,
          account_id: "90000000-0000-4000-8000-000000000001",
        },
      },
    };
    expect(courseJsonImportPayloadSchema.safeParse(reviewed).success).toBe(
      true,
    );
    expect(courseJsonExportResponseSchema.safeParse(portable).success).toBe(
      true,
    );
    expect(courseJsonExportResponseSchema.safeParse(reviewed).success).toBe(
      false,
    );
    expect(
      JSON.stringify(paths[exportPath].post.responses["200"]),
    ).not.toContain('"account_id"');
  });

  it("documents the shared payload, explicit publication and retryable receipt internally", () => {
    expect(requestSchema(importPath)).toMatchObject({
      required: ["p_request_id", "p_organisation_id", "p_payload", "p_publish"],
      properties: {
        p_request_id: { type: "string", format: "uuid" },
        p_organisation_id: {
          type: ["string", "null"],
          format: "uuid",
          description: expect.stringContaining("organisation_name"),
        },
        p_payload: z.toJSONSchema(courseJsonImportPayloadSchema, {
          io: "input",
        }),
        p_publish: {
          type: "boolean",
          description: expect.stringContaining("explicit offer.assignee"),
        },
      },
    });
    expect(paths[importPath].post.responses["200"]).toMatchObject({
      content: {
        "application/json": {
          schema: z.toJSONSchema(courseJsonImportReceiptSchema),
        },
      },
    });
    expect(paths[importPath].post.responses).toHaveProperty("409");
    for (const edition of [
      "customer-managed",
      "customer-self-hosted",
    ] as const) {
      const document = portalOpenApi(backend, true, {
        ...internalInstallationBrand,
        edition,
        installationId: "90000000-0000-4000-8000-000000000000",
      });
      expect(document.paths).not.toHaveProperty(exportPath);
      expect(document.paths).not.toHaveProperty(importPath);
    }
  });
});

describe("documented Premium course and spending operations", () => {
  it("documents course creation, bounded offset-aware sessions and the visibility response", () => {
    expect(requestSchema("/rest/v1/rpc/save_course_run")).toMatchObject({
      required: ["p_id", "p_payload"],
      properties: {
        p_id: { type: ["string", "null"] },
        p_payload: {
          required: ["template_id", "sessions"],
          properties: {
            sessions: {
              minItems: 1,
              maxItems: 60,
              items: {
                required: ["starts_at", "ends_at"],
                properties: {
                  starts_at: {
                    format: "date-time",
                    pattern: expect.any(String),
                  },
                },
              },
            },
            published: { type: "boolean", default: false },
          },
        },
      },
    });
    expect(
      paths["/rest/v1/rpc/set_course_visibility"].post.responses,
    ).toHaveProperty("204.description");
    expect(
      paths["/rest/v1/rpc/duplicate_course_run"].post.responses["200"],
    ).toMatchObject({
      content: { "application/json": { schema: { format: "uuid" } } },
    });
  });

  it("documents exactly the scoped course destinations shown in the workspace", () => {
    const destination =
      paths["/rest/v1/rpc/course_operation_destinations"].post;
    expect(
      destination.requestBody.content["application/json"].schema,
    ).toMatchObject({
      required: ["p_run_id"],
      properties: { p_run_id: { type: "string", format: "uuid" } },
    });
    expect(destination.responses["200"]).toMatchObject({
      content: {
        "application/json": {
          schema: {
            required: ["organisation", "lecturers", "jobs", "rooms"],
            additionalProperties: false,
            properties: {
              rooms: {
                items: {
                  additionalProperties: false,
                  required: ["id", "name"],
                },
              },
              jobs: {
                items: {
                  additionalProperties: false,
                  required: ["id", "title"],
                },
              },
            },
          },
        },
      },
    });
  });

  it("describes assignment changes with optional reads, bounded sessions and explicit transitions", () => {
    const prefix = "/rest/v1/rpc/";
    expect(requestSchema(prefix + "assignment_changes")).toMatchObject({
      required: [],
      properties: { p_id: { type: ["string", "null"], format: "uuid" } },
    });
    expect(
      paths[prefix + "assignment_changes"].post.responses["200"],
    ).toMatchObject({
      content: {
        "application/json": {
          schema: {
            type: "array",
            items: {
              properties: {
                retire_session_id: {
                  anyOf: [{ format: "uuid" }, { type: "null" }],
                },
                retired_session: {
                  anyOf: [
                    { required: ["session_id", "starts_at", "ends_at"] },
                    { type: "null" },
                  ],
                },
                direct_fee_correction: { type: "boolean" },
                direct_schedule_correction: { type: "boolean" },
                can_apply_direct_correction: { type: "boolean" },
                applied_as_correction: { type: "boolean" },
                review_mode: { const: "management" },
                can_review: { type: "boolean" },
                can_approve: { type: "boolean" },
                original: {
                  properties: {
                    amount: { type: ["number", "null"] },
                  },
                },
                proposed: {
                  properties: {
                    sessions: { items: { required: ["starts_at", "ends_at"] } },
                  },
                },
              },
            },
          },
        },
      },
    });
    expect(requestSchema(prefix + "save_assignment_change")).toMatchObject({
      properties: {
        p_payload: {
          required: ["reason", "changes"],
          properties: {
            changes: {
              oneOf: [
                {
                  additionalProperties: false,
                  properties: {
                    sessions: { maxItems: 60 },
                    terms: { maxLength: 12000 },
                  },
                },
                {
                  additionalProperties: false,
                  required: ["retire_session_id"],
                  properties: { retire_session_id: { format: "uuid" } },
                },
                {
                  additionalProperties: false,
                  required: ["direct_fee_correction", "amount", "total_amount"],
                  properties: {
                    direct_fee_correction: { const: true },
                    amount: { type: "number", multipleOf: 0.01 },
                    total_amount: { type: "number", multipleOf: 0.01 },
                  },
                },
                {
                  additionalProperties: false,
                  required: ["direct_schedule_correction", "sessions"],
                  properties: {
                    direct_schedule_correction: { const: true },
                    sessions: {
                      maxItems: 60,
                      items: { required: ["starts_at", "ends_at"] },
                    },
                  },
                },
              ],
            },
          },
        },
      },
    });
    for (const index of [0, 1, 2, 3]) {
      expect(
        requestSchema(prefix + "save_assignment_change"),
      ).not.toHaveProperty(
        `properties.p_payload.properties.changes.oneOf.${index}.properties.currency`,
      );
    }
    for (const rpc of ["save_assignment_change", "assignment_change_action"]) {
      expect(paths[prefix + rpc].post.responses).toHaveProperty("422");
      expect(paths[prefix + rpc].post.responses).toHaveProperty("423");
    }
    expect(requestSchema(prefix + "assignment_change_action")).toMatchObject({
      properties: {
        p_action: {
          enum: [
            "submit",
            "coordinate",
            "accept",
            "reject",
            "withdraw",
            "apply",
            "apply_direct_correction",
          ],
        },
      },
    });
  });

  it("publishes migrated scalar, table and defaulted signatures across business areas", () => {
    expect(Object.keys(paths).length).toBeGreaterThan(250);
    expect(requestSchema("/rest/v1/rpc/job_discovery")).toMatchObject({
      required: [],
      properties: {
        p_filters: {
          type: "object",
          additionalProperties: false,
          properties: { include_history: { type: "boolean", default: false } },
        },
        p_cursor: {
          anyOf: [
            { required: ["id", "number", "text", "fingerprint"] },
            { type: "null" },
          ],
        },
        p_limit: { type: "integer", minimum: 1, maximum: 100, default: 50 },
      },
    });
    expect(requestSchema("/rest/v1/rpc/claim_job").required).toEqual([
      "p_job_id",
      "p_idempotency_key",
      "p_terms_version",
    ]);
    expect(paths["/rest/v1/rpc/portal_access"].post).toMatchObject({
      security: [{ publicApiKey: [], bearerAuth: [] }],
      responses: {
        "412": {
          content: {
            "application/json": {
              schema: { properties: { code: { const: "PT412" } } },
            },
          },
        },
        "428": {
          content: {
            "application/json": {
              schema: { properties: { code: { const: "PT428" } } },
            },
          },
        },
        "200": {
          content: {
            "application/json": { schema: { type: "boolean" } },
          },
        },
      },
    });
    expect(paths["/rest/v1/rpc/my_course_workspaces"].post).toMatchObject({
      "x-luminovia-rest-gate": {
        postgresRole: "authenticated",
        participantSession: true,
        guestSession: false,
      },
    });
    expect(paths["/rest/v1/rpc/client_requests"].post).toMatchObject({
      "x-luminovia-rest-gate": {
        participantSession: false,
        guestSession: false,
      },
      requestBody: {
        required: false,
        content: {
          "application/json": {
            schema: {
              required: [],
              properties: { p_request_id: { type: "string", format: "uuid" } },
              dependentRequired: { p_request_id: ["p_organisation_id"] },
            },
          },
        },
      },
      responses: {
        "200": {
          content: {
            "application/json": {
              schema: {
                type: "array",
                items: { properties: { id: { format: "uuid" } } },
              },
            },
          },
        },
      },
    });
    expect(
      paths["/rest/v1/rpc/set_company_lecturer"].post.responses,
    ).toMatchObject({
      "204": { description: expect.any(String) },
    });
    expect(
      paths["/rest/v1/rpc/set_company_lecturer"].post.responses,
    ).not.toHaveProperty("200");
    expect(paths["/rest/v1/rpc/cancel_client_request"].post).toMatchObject({
      responses: { "204": { description: expect.any(String) } },
    });
    expect(
      isDocumentedRequest(
        backend + "/rest/v1/rpc/client_requests",
        "POST",
        backend,
      ),
    ).toBe(true);
  });

  it("keeps dormant customer instructor routes out of the internal API explorer and download", () => {
    for (const path of [
      "/rest/v1/rpc/academy_assign_course_instructor",
      "/rest/v1/rpc/academy_release_course_instructor",
      "/rest/v1/rpc/academy_course_instructor_candidates",
    ]) {
      expect(portalOpenApi(backend).paths).not.toHaveProperty(path);
      expect(isDocumentedRequest(backend + path, "POST", backend)).toBe(false);
    }
  });

  it("describes secret-bearing RPCs only in the noninteractive download", () => {
    const download = portalOpenApi(backend);
    for (const name of [
      "save_calendar_subscription",
      "save_mail_configuration",
      "issue_company_integration_key",
      "company_accounting_webhook_subscribe",
      "company_course_webhook_subscribe",
    ]) {
      const path = "/rest/v1/rpc/" + name;
      expect(download.paths[path].post).toBeDefined();
      expect(paths).not.toHaveProperty(path);
      expect(isDocumentedRequest(backend + path, "POST", backend)).toBe(false);
    }
  });

  it("publishes separate exact accounting events only for the internal download", () => {
    const path = "/rest/v1/rpc/company_accounting_webhook_subscribe";
    expect(portalOpenApi(backend).paths[path]).toMatchObject({
      post: {
        requestBody: {
          content: {
            "application/json": {
              schema: {
                required: ["p_organisation", "p_integration", "p_destination"],
              },
            },
          },
        },
      },
    });
    expect(portalOpenApi(backend)).toHaveProperty(
      "webhooks.companyAccountingEvent.post.requestBody.content.application/json.schema",
      expect.objectContaining({
        additionalProperties: false,
        required: ["id", "type", "version", "occurred_at", "invoice_id"],
        properties: expect.objectContaining({
          type: {
            enum: [
              "invoice.registered",
              "payment.recorded",
              "payment.reversed",
              "credit_note.applied",
              "credit_note.reversed",
              "refund.recorded",
              "refund.reversed",
            ],
          },
        }),
      }),
    );
    for (const edition of [
      "customer-managed",
      "customer-self-hosted",
    ] as const) {
      const document = portalOpenApi(backend, true, {
        ...internalInstallationBrand,
        edition,
        installationId: "90000000-0000-4000-8000-000000000000",
      });
      expect(document).not.toHaveProperty("webhooks.companyAccountingEvent");
      expect(document.paths).not.toHaveProperty(path);
    }
  });

  it("documents the signed receiver event only in the downloadable contract", () => {
    expect(portalOpenApi(backend, false)).not.toHaveProperty("webhooks");
    expect(portalOpenApi(backend)).toHaveProperty(
      "webhooks.companyCourseEvent.post",
      expect.objectContaining({
        parameters: expect.arrayContaining([
          expect.objectContaining({
            name: "X-Luminovia-Signature",
            required: true,
          }),
        ]),
        responses: expect.objectContaining({ "2XX": expect.any(Object) }),
      }),
    );
  });

  it.each([
    [
      "set_course_exam_required",
      "20261121021231_company_premium_course_exams.sql",
    ],
    [
      "share_course_exam_pdf",
      "20261121021231_company_premium_course_exams.sql",
    ],
    [
      "remove_course_exam_pdf",
      "20261121021231_company_premium_course_exams.sql",
    ],
    [
      "course_chat_rooms",
      "20261121022414_premium_course_chat_participant_access.sql",
    ],
    [
      "course_chat_messages",
      "20261121022414_premium_course_chat_participant_access.sql",
    ],
    [
      "send_course_chat_message",
      "20261121022414_premium_course_chat_participant_access.sql",
    ],
    [
      "course_workspace_action",
      "20261120110000_company_premium_entitlement.sql",
    ],
    [
      "company_monthly_accepted_spending",
      "20261121022959_company_monthly_accepted_spending.sql",
    ],
    [
      "course_session_register",
      "20261121021808_course_session_attendance_register.sql",
    ],
    [
      "save_course_session_attendance",
      "20261121021808_course_session_attendance_register.sql",
    ],
    [
      "attach_course_session_evidence",
      "20261121021808_course_session_attendance_register.sql",
    ],
  ])("exposes only an existing public RPC: %s", async (name, migration) => {
    expect(await readMigrationText(migration)).toMatch(
      new RegExp(
        `(?:create|replace) (?:or replace )?function public\\.${name}\\(`,
      ),
    );
    expect(paths[`/rest/v1/rpc/${name}`]?.post).toBeDefined();
    expect(
      isDocumentedRequest(`${backend}/rest/v1/rpc/${name}`, "POST", backend),
    ).toBe(true);
  });

  it("matches the course chat DTO and keeps operational chat out of the explorer", () => {
    expect(requestSchema("/rest/v1/rpc/course_chat_messages")).toMatchObject({
      required: ["p_room_id"],
      properties: { p_limit: { minimum: 1, maximum: 100, default: 50 } },
    });
    expect(paths["/rest/v1/rpc/course_chat_messages"].post).toMatchObject({
      responses: {
        "200": {
          content: {
            "application/json": {
              schema: {
                maxItems: 100,
                items: { properties: { deleted_at: { format: "date-time" } } },
              },
            },
          },
        },
      },
    });
    expect(paths).not.toHaveProperty("/rest/v1/rpc/chat_messages");
    expect(paths).not.toHaveProperty("/rest/v1/rpc/send_message");
    expect(
      requestSchema("/rest/v1/rpc/send_course_chat_message"),
    ).toMatchObject({
      properties: { p_body: { minLength: 1, maxLength: 8000 } },
    });
    expect(
      requestSchema("/rest/v1/rpc/send_course_chat_attachment"),
    ).toMatchObject({
      properties: { p_body: { maxLength: 8000 } },
    });
  });

  it("types the bounded fields of company Premium settings and retained summaries", () => {
    const schema = (name: string) =>
      (
        paths["/rest/v1/rpc/" + name].post.responses["200"] as {
          content: Record<string, { schema: unknown }>;
        }
      ).content["application/json"].schema;
    expect(schema("company_premium_settings")).toMatchObject({
      type: "array",
      items: {
        required: ["organisation_id", "enabled", "version", "updated_at"],
        additionalProperties: false,
      },
    });
    expect(schema("set_company_premium")).toMatchObject({
      properties: {
        status: { enum: ["updated", "unchanged", "conflict"] },
      },
      additionalProperties: false,
    });
    expect(requestSchema("/rest/v1/rpc/retained_company_lms").required).toEqual(
      ["p_organisation_id"],
    );
    expect(schema("retained_company_lms")).toMatchObject({
      additionalProperties: false,
      properties: {
        courses: {
          items: {
            additionalProperties: false,
            required: expect.arrayContaining([
              "attendance_entries",
              "course_group_messages",
              "resources",
            ]),
            properties: {
              resources: {
                items: {
                  required: ["name", "version", "audience", "removed"],
                  additionalProperties: false,
                },
              },
            },
          },
        },
      },
    });
  });

  it("documents the native gradebook query arguments and required course identifier", () => {
    const overview = requestSchema("/rest/v1/rpc/course_gradebook");
    expect(overview.required).toEqual(["p_run_id"]);
    expect(Object.keys(overview.properties)).toEqual([
      "p_run_id",
      "p_offset",
      "p_limit",
    ]);
    const history = requestSchema("/rest/v1/rpc/course_gradebook_history");
    expect(history.required).toEqual(["p_run_id"]);
    expect(Object.keys(history.properties)).toEqual([
      "p_run_id",
      "p_user_id",
      "p_before_revision",
      "p_limit",
    ]);
    expect(
      requestSchema("/rest/v1/rpc/course_gradebook_export").required,
    ).toEqual(["p_run_id"]);
  });

  it("documents resource, teaching and self-service learning action payloads", async () => {
    const actions = requestSchema("/rest/v1/rpc/course_workspace_action").oneOf;
    expect(
      actions.map(
        (schema: { properties: { p_action: { const: string } } }) =>
          schema.properties.p_action.const,
      ),
    ).toEqual([
      "resource_share",
      "resource_remove",
      "resource_acknowledge",
      "attendance_report",
      "attendance_verify",
      "preparation_create",
      "preparation_toggle",
      "contact_select",
      "notebook",
      "question",
      "answer",
      "feedback",
      "quiz_config",
      "quiz_attempt",
      "completion_issue",
      "completion_revoke",
      "gradebook_policy",
      "gradebook_publish",
      "gradebook_correct",
    ]);
    expect(actions[0].properties.p_payload.required).toEqual([
      "version_id",
      "audience",
      "category",
    ]);
    expect(actions[4].properties.p_payload.required).toEqual([
      "session_id",
      "user_id",
      "state",
      "minutes",
      "reason",
    ]);
    expect(paths["/rest/v1/rpc/course_workspace_action"].post).toMatchObject({
      description: expect.stringContaining(
        "immutable staff, company or lecturer ownership",
      ),
    });
    expect(
      await readMigrationText("20261121123000_course_resource_ownership.sql"),
    ).toContain(
      "private.course_resource_command(p_run_id, p_action, p_payload)",
    );
    expect(paths).not.toHaveProperty("/rest/v1/rpc/course_resource_command");
  });

  it("keeps participant onboarding schema and REST gates aligned", () => {
    const rpc = (name: string) => paths[`/rest/v1/rpc/${name}`].post;
    expect(rpc("my_company_participant_invitations")).toMatchObject({
      requestBody: { required: false },
      "x-luminovia-rest-gate": { participantSession: true },
      responses: {
        "200": {
          content: {
            "application/json": {
              schema: {
                items: {
                  required: [
                    "organisation_id",
                    "organisation_name",
                    "version",
                    "expires_at",
                    "source",
                  ],
                },
              },
            },
          },
        },
      },
    });
    expect(rpc("accept_company_participant_invitation")).toMatchObject({
      "x-luminovia-rest-gate": { participantSession: true },
    });
    expect(rpc("manage_course_enrolment")).toMatchObject({
      responses: { "204": { description: expect.any(String) } },
    });
    expect(rpc("manage_course_enrolment").responses).not.toHaveProperty("200");
    expect(rpc("cancel_own_course_enrolment")).toMatchObject({
      responses: { "204": { description: expect.any(String) } },
    });
  });

  it("types the session register, versioned correction and retained PDF evidence", async () => {
    expect(
      requestSchema("/rest/v1/rpc/course_session_register").required,
    ).toEqual(["p_run_id", "p_session_id"]);
    expect(
      requestSchema("/rest/v1/rpc/save_course_session_attendance").required,
    ).toEqual([
      "p_run_id",
      "p_session_id",
      "p_user_id",
      "p_status",
      "p_arrival_at",
      "p_departure_at",
      "p_note",
      "p_reason",
      "p_expected_version",
    ]);
    expect(
      requestSchema("/rest/v1/rpc/attach_course_session_evidence").required,
    ).toEqual(["p_run_id", "p_session_id", "p_version_id"]);
    expect(paths["/rest/v1/rpc/course_session_register"].post).toMatchObject({
      responses: {
        "200": {
          content: {
            "application/json": {
              schema: {
                required: [
                  "session_id",
                  "starts_at",
                  "ends_at",
                  "time_zone",
                  "rows",
                  "evidence",
                  "history",
                ],
                properties: {
                  rows: {
                    items: {
                      required: [
                        "user_id",
                        "name",
                        "status",
                        "arrival_at",
                        "departure_at",
                        "note",
                        "version",
                      ],
                    },
                  },
                  evidence: {
                    items: {
                      required: [
                        "id",
                        "resource_id",
                        "version_id",
                        "name",
                        "attached_at",
                      ],
                    },
                  },
                  history: {
                    items: {
                      additionalProperties: false,
                      properties: {
                        actor_id: { format: "uuid" },
                        new_state: {
                          anyOf: [
                            {
                              required: ["state", "minutes"],
                              additionalProperties: false,
                            },
                            {
                              required: [
                                "state",
                                "minutes",
                                "arrival_at",
                                "departure_at",
                                "staff_note",
                                "register_status",
                              ],
                              additionalProperties: false,
                            },
                          ],
                        },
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
    expect(
      paths["/rest/v1/rpc/save_course_session_attendance"].post,
    ).toMatchObject({
      responses: {
        "200": {
          content: {
            "application/json": {
              schema: {
                required: ["status", "version", "minutes"],
              },
            },
          },
        },
      },
    });
    expect(
      paths["/rest/v1/rpc/attach_course_session_evidence"].post,
    ).toMatchObject({
      responses: {
        "200": {
          content: {
            "application/json": {
              schema: {
                required: ["id", "resource_id", "version_id"],
              },
            },
          },
        },
      },
    });
    expect(
      await readMigrationText(
        "20261121021808_course_session_attendance_register.sql",
      ),
    ).toContain("Retained attendance evidence cannot be unshared");
  });

  it("describes the actual protected gateways and company spending DTO", () => {
    const documentInput = source(
      "backend/src/invoice_repository/file_worker/document_input.rs",
    );
    expect(documentInput).toContain(
      '"resource" | "exam" | "completion" | "attendance_evidence" if only(&["id"])',
    );
    expect(documentInput).toContain(
      '"attendance" | "attendance_session" if only(&["id", "format"])',
    );
    expect(source("backend/src/bin/worker/document_http.rs")).toMatch(
      /content_type\s*\.split\(';'\)\s*\.next\(\)\s*\.is_some_and\(\|t\| t\.trim\(\)\.eq_ignore_ascii_case\("multipart\/form-data"\)\)/,
    );
    expect(requestSchema("/functions/v1/course-documents").oneOf).toMatchObject(
      [
        {
          properties: {
            kind: {
              enum: [
                "resource",
                "exam",
                "completion",
                "wiki_resource",
                "attendance_evidence",
              ],
            },
          },
          required: ["kind", "id"],
        },
        {
          properties: {
            kind: { const: "attendance" },
            format: { const: "pdf" },
          },
          required: ["kind", "id"],
        },
        {
          properties: {
            kind: { const: "attendance_session" },
            format: { enum: ["pdf", "csv"] },
          },
          required: ["kind", "id"],
        },
        {
          properties: {
            kind: { const: "qualification_passport" },
            locale: { enum: ["de", "en"] },
          },
          required: ["kind", "locale"],
        },
        {
          properties: { kind: { const: "request_resource" } },
          required: ["kind", "id", "request_id"],
        },
        {
          properties: {
            kind: { const: "assignment_confirmation" },
            locale: { enum: ["de", "en"] },
          },
          required: ["kind", "id"],
        },
        {
          properties: {
            kind: { const: "earnings_statement" },
            all: { type: "boolean" },
          },
          required: ["kind", "from", "until"],
        },
        {
          properties: { kind: { const: "course_chat_attachment" } },
          required: ["kind", "id", "version_id"],
        },
        {
          properties: { kind: { const: "course_chat_attachment" } },
          required: ["kind", "id", "version_id", "organisation_id", "reason"],
        },
        {
          properties: {
            kind: { const: "retained_course_file" },
            file_kind: { enum: ["exam", "material"] },
            reason: { minLength: 8, maxLength: 300 },
          },
          required: [
            "kind",
            "organisation_id",
            "run_id",
            "id",
            "version_id",
            "file_kind",
            "reason",
          ],
        },
        {
          properties: { kind: { const: "participant_submission" } },
          required: ["kind", "id", "version_id"],
        },
        {
          properties: { kind: { const: "teaching_outline" } },
          required: ["kind", "id", "version_id"],
        },
        {
          properties: {
            kind: { const: "portfolio_evidence" },
            revision: { type: "integer", minimum: 1, maximum: 30 },
            shared: { type: "boolean" },
          },
          required: ["kind", "id", "version_id", "revision", "shared"],
        },
      ],
    );
    expect(
      paths["/functions/v1/course-documents"].post.responses,
    ).toMatchObject({
      "200": {
        headers: {
          "Cache-Control": { schema: { const: "no-store, private" } },
        },
        content: {
          "text/plain": { schema: { format: "binary" } },
          "text/csv": { schema: { format: "binary" } },
        },
      },
      "403": {
        content: {
          "application/json": {
            schema: {
              required: ["error"],
              properties: {
                error: {
                  enum: [
                    "origin_not_allowed",
                    "document_unavailable",
                    "document_changed_or_revoked",
                  ],
                },
              },
            },
          },
        },
      },
    });
    expect(
      requestSchema("/rest/v1/rpc/send_course_chat_attachment").required,
    ).toEqual([
      "p_room_id",
      "p_body",
      "p_client_id",
      "p_document_id",
      "p_version_id",
    ]);
    expect(paths["/functions/v1/files"].post).toMatchObject({
      responses: {
        "200": {
          content: {
            "application/json": {
              schema: {
                properties: {
                  document: {
                    required: expect.arrayContaining([
                      "id",
                      "owner_id",
                      "scope",
                      "size_bytes",
                      "status",
                      "current_version_id",
                    ]),
                  },
                },
              },
            },
          },
        },
        "422": {
          content: {
            "application/json": {
              schema: {
                required: ["error"],
                properties: {
                  error: { enum: ["scan_rejected"] },
                  document_id: { format: "uuid" },
                },
              },
            },
          },
        },
      },
      requestBody: {
        content: {
          "multipart/form-data": {
            schema: {
              required: ["file", "client_id"],
              dependentRequired: { assignment_id: ["course_run_id"] },
              dependentSchemas: {
                course_run_id: {
                  required: ["course_run_id", "client_id", "file"],
                  properties: { assignment_id: { format: "uuid" } },
                },
              },
              properties: {
                message_only: { const: "true" },
                course_chat: { const: "true" },
              },
            },
          },
          "application/json": {
            schema: {
              oneOf: expect.arrayContaining([
                expect.objectContaining({
                  required: ["action", "evidence_id"],
                }),
                expect.objectContaining({ required: ["action", "id"] }),
              ]),
            },
          },
        },
      },
    });
    expect(
      paths["/rest/v1/rpc/company_monthly_accepted_spending"].post,
    ).toMatchObject({
      responses: {
        "200": {
          content: {
            "application/json": {
              schema: {
                items: {
                  required: [
                    "organisation_id",
                    "organisation_name",
                    "time_zone",
                    "currency",
                    "month_start",
                    "gross_amount",
                    "claim_count",
                  ],
                },
              },
            },
          },
        },
      },
    });
  });

  it("never offers internal or service-key operations to the session explorer", () => {
    for (const path of [
      "/rest/v1/rpc/course_document_access",
      "/rest/v1/rpc/course_chat_attachment_access",
      "/rest/v1/rpc/reserve_course_chat_document",
      "/rest/v1/rpc/course_resource_command",
      "/rest/v1/rpc/deletion_upload_begin",
      "/functions/v1/company-integration",
    ]) {
      expect(paths).not.toHaveProperty(path);
      expect(isDocumentedRequest(backend + path, "POST", backend)).toBe(false);
    }
  });
});

describe("versioned JSON planning and company review", () => {
  const id = "90000000-0000-4000-8000-000000000001";
  const request = "90000000-0000-4000-8000-000000000002";
  const fn = (name: string) => `/rest/v1/rpc/${name}`;
  const parseRequest = (name: string) =>
    z.fromJSONSchema(
      requestSchema(fn(name)) as Parameters<typeof z.fromJSONSchema>[0],
    );
  const lifecycle = { id, expected_version: 2, action: "publish" };
  const time = {
    starts_at: "2062-06-05T10:00:00+02:00",
    ends_at: "2062-06-05T11:00:00+02:00",
    time_zone: "Europe/Berlin",
  };

  it("uses GET and POST only for the three stable reads", () => {
    for (const [name, required] of [
      ["job_direct_edit_snapshot", ["p_job_id"]],
      ["course_catalogue_json_read", ["p_kind", "p_id"]],
      ["json_calendar_snapshot", ["p_scope", "p_from", "p_to"]],
    ] as const) {
      const path = paths[fn(name)];
      expect(requestSchema(fn(name)).required).toEqual(required);
      expect(path.get).toMatchObject({
        parameters: required.map((name) => ({
          name,
          in: "query",
          required: true,
        })),
        responses: path.post.responses,
      });
      expect(JSON.stringify(path)).not.toContain('"$ref"');
    }
    for (const name of [
      "apply_job_direct_edit",
      "course_catalogue_json_apply",
      "apply_json_calendar_commands",
      "submit_company_assignment_change",
      "decide_company_assignment_change",
    ]) {
      const path = paths[fn(name)];
      expect(path.post.responses).toHaveProperty("409");
      expect(path.get).toBeUndefined();
      expect(JSON.stringify(path)).not.toContain('"$ref"');
    }
  });

  it("uses the current job revision and an audit reason", () => {
    const patch = parseRequest("apply_job_direct_edit");
    const edit = {
      p_job_id: id,
      p_request_id: request,
      p_expected_version: 2,
      p_reason: "Update the agreed scope",
      p_payload: { amount: 125, rate_unit: "per_hour" },
    };
    expect(patch.safeParse(edit).success).toBe(true);
    expect(patch.safeParse({ ...edit, p_reason: "no" }).success).toBe(false);
    expect(patch.safeParse({ ...edit, p_expected_version: 0 }).success).toBe(
      false,
    );
    expect(
      patch.safeParse({ ...edit, p_payload: { user_id: id } }).success,
    ).toBe(false);
    expect(
      patch.safeParse({ ...edit, p_payload: { status: "archived" } }).success,
    ).toBe(true);

    const job = paths[fn("job_direct_edit_snapshot")];
    const response = job.post.responses["200"];
    expect(response).toMatchObject({
      content: {
        "application/json": {
          schema: {
            properties: {
              can_edit_compensation: { type: "boolean" },
              can_edit_gross: { type: "boolean" },
            },
          },
        },
      },
    });
  });

  it("matches catalogue patches to their kind and the native revision", () => {
    const patch = parseRequest("course_catalogue_json_apply");
    const company = {
      p_kind: "company",
      p_id: id,
      p_revision: "a".repeat(64),
      p_request_id: request,
      p_patch: { name: "Fictional organisation", tags: ["public sector"] },
    };
    expect(patch.safeParse(company).success).toBe(true);
    expect(patch.safeParse({ ...company, p_revision: "stale" }).success).toBe(
      false,
    );
    expect(patch.safeParse({ ...company, p_patch: {} }).success).toBe(false);
    expect(
      patch.safeParse({ ...company, p_patch: { tags: ["x".repeat(61)] } })
        .success,
    ).toBe(false);
    expect(
      patch.safeParse({ ...company, p_patch: { tags: Array(21).fill("tag") } })
        .success,
    ).toBe(false);
    expect(
      patch.safeParse({ ...company, p_patch: { active: true } }).success,
    ).toBe(false);
    expect(
      patch.safeParse({
        ...company,
        p_kind: "company_lms",
        p_patch: { active: true },
      }).success,
    ).toBe(true);
  });

  it("parses operation-specific calendar fields without granting cross-scope actions", () => {
    const patch = parseRequest("apply_json_calendar_commands");
    const accepts = (scope: string, ...operations: object[]) =>
      patch.safeParse({
        p_request_id: request,
        p_payload: {
          scope,
          operations,
          version: 1,
          format: "luminovia.calendar.commands",
        },
      }).success;
    const event = {
      action: "create",
      values: { ...time, title: "Fictional appointment" },
    };
    expect(accepts("personal", event)).toBe(true);
    expect(accepts("personal", { ...event, id })).toBe(false);
    expect(
      accepts("personal", {
        ...event,
        values: {
          ...time,
          title: "Missing offset",
          starts_at: "2062-06-05T10:00:00",
        },
      }),
    ).toBe(false);
    expect(accepts("personal", lifecycle)).toBe(false);
    expect(
      accepts("personal", {
        ...lifecycle,
        action: "delete",
        expected_version: 0,
      }),
    ).toBe(false);
    expect(
      accepts("availability", {
        action: "create",
        values: { ...time, kind: "available", share_with_management: false },
      }),
    ).toBe(true);
    expect(
      accepts("availability", {
        action: "update",
        id,
        expected_version: 2,
        values: { description: "Wrong scope" },
      }),
    ).toBe(false);
    expect(accepts("global", lifecycle)).toBe(true);
    expect(
      accepts("global", { ...lifecycle, values: { title: "Anything" } }),
    ).toBe(false);
    expect(accepts("global", { ...lifecycle, action: "delete" })).toBe(false);
    expect(accepts("global", ...Array(101).fill(event))).toBe(false);
  });

  it("validates paired customer amounts and a rejection reason", () => {
    const submit = parseRequest("submit_company_assignment_change");
    const proposal = {
      p_claim_id: id,
      p_request_id: request,
      p_payload: {
        reason: "Changed room availability",
        changes: { location: "Room 1" },
      },
    };
    expect(submit.safeParse(proposal).success).toBe(true);
    const priced = (changes: object) => ({
      ...proposal,
      p_payload: { ...proposal.p_payload, source_version: 3, changes },
    });
    expect(submit.safeParse(priced({ gross_amount: 150 })).success).toBe(false);
    expect(submit.safeParse(priced({ rate_unit: "per_hour" })).success).toBe(
      false,
    );
    expect(
      submit.safeParse(priced({ gross_amount: 150, gross_total_amount: 300 }))
        .success,
    ).toBe(true);
    expect(
      submit.safeParse(priced({ amount: 150, total_amount: 300 })).success,
    ).toBe(false);

    const decide = parseRequest("decide_company_assignment_change");
    const base = { p_id: id, p_request_id: request, p_expected_version: 2 };
    expect(
      decide.safeParse({ ...base, p_action: "approve", p_note: "" }).success,
    ).toBe(true);
    expect(
      decide.safeParse({ ...base, p_action: "reject", p_note: "" }).success,
    ).toBe(false);
    expect(
      decide.safeParse({
        ...base,
        p_action: "reject",
        p_note: "Room unavailable",
      }).success,
    ).toBe(true);
    expect(
      decide.safeParse({
        ...base,
        p_action: "apply",
        p_note: "Room unavailable",
      }).success,
    ).toBe(false);
  });
});
