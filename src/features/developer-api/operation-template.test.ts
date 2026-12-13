// @vitest-environment node
/** The operation downloads use documented request fields and never copy credentials. */
import { expect, it } from "vitest";
import {
  operationRequestTemplate,
  operationSchemaExtract,
  type DownloadableOperation,
} from "./operation-template";

const endpoint: DownloadableOperation = {
  section: "paths",
  path: "/records/{id}",
  method: "patch",
  metadata: {
    parameters: [
      { name: "id", in: "path", schema: { type: "string", format: "uuid" } },
    ],
  },
  operation: {
    parameters: [
      {
        name: "X-API-Key",
        in: "header",
        required: true,
        schema: { const: "secret-header-fixture" },
      },
      {
        name: "custom",
        in: "cookie",
        required: true,
        schema: { const: "secret-cookie-fixture" },
      },
      {
        name: "cursor",
        in: "query",
        required: false,
        schema: { type: "string" },
      },
    ],
    requestBody: {
      content: {
        "application/json": {
          schema: { $ref: "#/components/schemas/RecordPatch" },
        },
      },
    },
  },
};

const document = {
  openapi: "3.1.0",
  paths: { "/elsewhere": { get: {} } },
  security: [{ bearerAuth: [] }],
  components: {
    schemas: {
      RecordPatch: {
        allOf: [
          {
            type: "object",
            properties: { locale: { enum: ["de", "en"] } },
            required: ["locale"],
          },
          {
            type: "object",
            properties: {
              password: { type: "string", default: "secret-password-fixture" },
            },
            required: ["password"],
          },
        ],
      },
    },
  },
};

it("downloads a starter with inherited parameters, required payload and placeholders", () => {
  const request = operationRequestTemplate(endpoint, document);
  expect(request).toMatchObject({
    method: "PATCH",
    path_parameters: { id: "00000000-0000-4000-8000-000000000001" },
    headers: { "X-API-Key": null },
    cookies: { custom: null },
    content_type: "application/json",
    body: { locale: "de", password: null },
    inputs_to_review: [
      "path.id",
      "header.X-API-Key",
      "cookie.custom",
      "body.password",
    ],
  });
  expect(request).not.toHaveProperty("query");
  expect(JSON.stringify(request)).not.toContain("secret-");
});

it("keeps the original parameters, security and components for the selected method", () => {
  expect(operationSchemaExtract(endpoint, document)).toMatchObject({
    openapi: "3.1.0",
    paths: {
      [endpoint.path]: { ...endpoint.metadata, patch: endpoint.operation },
    },
    security: document.security,
    components: document.components,
  });
  expect(
    operationSchemaExtract({ ...endpoint, section: "webhooks" }, document),
  ).toMatchObject({
    paths: {},
    webhooks: { [endpoint.path]: { patch: endpoint.operation } },
  });
});
