/** Build credential-free request starters and exact schema extracts from delivered OpenAPI. */
import type { HttpMethod } from "./operation-link";

type JsonObject = Record<string, unknown>;
export type DownloadableOperation = {
  section: "paths" | "webhooks";
  path: string;
  method: HttpMethod;
  operation: object;
  metadata: JsonObject;
};

function record(value: unknown): JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as JsonObject)
    : {};
}

function requiredNames(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((name): name is string => typeof name === "string")
    : [];
}

/** Follow local schema pointers only; downloading a template never visits a remote reference. */
function referenced(schema: JsonObject, document: JsonObject) {
  const pointer = schema.$ref;
  if (typeof pointer !== "string" || !pointer.startsWith("#/")) return schema;
  let value: unknown = document;
  for (const token of pointer.slice(2).split("/")) {
    const key = token.replace(/~1/g, "/").replace(/~0/g, "~");
    const node = record(value);
    if (!Object.hasOwn(node, key)) return schema;
    value = node[key];
  }
  return record(value);
}

const credentialField =
  /(?:^|[_-])(?:authorization|api[-_]?key|password|passphrase|secret|token|credentials?|private[-_]?key|service[-_]?role|cookie|session|bearer)(?:[_-]|$)/i;

/** Always replace credentials and uncertain required values with explicit prompts. */
function starter(
  raw: unknown,
  document: JsonObject,
  input: Set<string>,
  location: string,
  depth = 0,
): unknown {
  const schema = referenced(record(raw), document);
  const field = (location.split(".").at(-1) ?? "").replace(
    /([a-z])([A-Z])/g,
    "$1_$2",
  );
  if (
    depth > 10 ||
    schema.format === "password" ||
    credentialField.test(field)
  ) {
    input.add(location);
    return null;
  }

  if (Array.isArray(schema.allOf)) {
    const parts = schema.allOf.map((part) =>
      referenced(record(part), document),
    );
    const base = { ...schema };
    delete base.allOf;
    return starter(
      {
        ...base,
        ...Object.assign({}, ...parts),
        properties: Object.assign(
          {},
          record(base.properties),
          ...parts.map((part) => record(part.properties)),
        ),
        required: [
          ...new Set(
            [base, ...parts].flatMap((part) => requiredNames(part.required)),
          ),
        ],
      },
      document,
      input,
      location,
      depth + 1,
    );
  }
  const choices = schema.oneOf ?? schema.anyOf;
  if (Array.isArray(choices) && choices.length) {
    const chosen =
      choices.find((value) => record(value).type !== "null") ?? choices[0];
    const branch = referenced(record(chosen), document);
    const base = { ...schema };
    delete base.oneOf;
    delete base.anyOf;
    return starter(
      {
        ...base,
        ...branch,
        ...(base.properties || branch.properties
          ? {
              properties: {
                ...record(base.properties),
                ...record(branch.properties),
              },
              required: [
                ...new Set([
                  ...requiredNames(base.required),
                  ...requiredNames(branch.required),
                ]),
              ],
            }
          : {}),
      },
      document,
      input,
      location,
      depth + 1,
    );
  }

  const type = Array.isArray(schema.type)
    ? (schema.type.find((value) => value !== "null") ?? "null")
    : schema.type;
  // Object examples can contain opaque credentials, so construct them from
  // their field schemas instead of copying an entire documented payload.
  for (const value of [
    schema.const,
    schema.default,
    ...(Array.isArray(schema.enum) ? schema.enum.slice(0, 1) : []),
  ]) {
    if (
      value === null ||
      typeof value === "number" ||
      typeof value === "boolean" ||
      (typeof value === "string" && type !== "object" && type !== "array")
    )
      return value;
  }
  if (type === "object" || schema.properties) {
    const properties = record(schema.properties);
    return Object.fromEntries(
      requiredNames(schema.required).map((name) => [
        name,
        starter(
          properties[name],
          document,
          input,
          `${location}.${name}`,
          depth + 1,
        ),
      ]),
    );
  }
  if (type === "array") {
    const needed = typeof schema.minItems === "number" ? schema.minItems : 0;
    if (needed > 1) input.add(location);
    return Array.from({ length: Math.min(1, needed) }, (_, index) =>
      starter(
        schema.items,
        document,
        input,
        `${location}[${index}]`,
        depth + 1,
      ),
    );
  }
  if (type === "null") return null;
  input.add(location);
  if (type === "boolean") return false;
  if (type === "integer" || type === "number")
    return typeof schema.minimum === "number" ? schema.minimum : 0;
  if (schema.format === "uuid") return "00000000-0000-4000-8000-000000000001";
  if (schema.format === "date-time") return "2027-10-25T09:00:00+02:00";
  if (schema.format === "date") return "2027-10-25";
  if (schema.format === "email") return "beispiel@example.invalid";
  if (schema.format === "uri" || schema.format === "url")
    return "https://example.invalid/";
  return type === "string" ? "<value>" : null;
}

/** Export a request description, without replaying it or supplying a session. */
export function operationRequestTemplate(
  endpoint: DownloadableOperation,
  document: object,
) {
  const source = record(document);
  const operation = record(endpoint.operation);
  const requiredInputs = new Set<string>();
  const buckets = {
    path: new Map<string, unknown>(),
    query: new Map<string, unknown>(),
    header: new Map<string, unknown>(),
    cookie: new Map<string, unknown>(),
  };
  const pathParams = Array.isArray(endpoint.metadata.parameters)
    ? endpoint.metadata.parameters
    : [];
  const operationParams = Array.isArray(operation.parameters)
    ? operation.parameters
    : [];
  const parameters = new Map<string, JsonObject>();
  for (const raw of [...pathParams, ...operationParams]) {
    const parameter = referenced(record(raw), source);
    if (typeof parameter.name === "string" && typeof parameter.in === "string")
      parameters.set(`${parameter.in}:${parameter.name}`, parameter);
  }
  for (const parameter of parameters.values()) {
    const field = parameter.name as string;
    const where = parameter.in as string;
    if (
      !Object.hasOwn(buckets, where) ||
      (where !== "path" && parameter.required !== true)
    )
      continue;
    const bucket = buckets[where as keyof typeof buckets];
    const location = `${where}.${field}`;
    if (where === "cookie") {
      requiredInputs.add(location);
      bucket.set(field, null);
    } else {
      bucket.set(
        field,
        starter(parameter.schema, source, requiredInputs, location),
      );
    }
  }
  const request = referenced(record(operation.requestBody), source);
  const content = record(request.content);
  const contentType = Object.hasOwn(content, "application/json")
    ? "application/json"
    : Object.keys(content)[0];
  const bodySchema = record(content[contentType]).schema;
  return {
    method: endpoint.method.toUpperCase(),
    path: endpoint.path,
    ...(buckets.path.size
      ? { path_parameters: Object.fromEntries(buckets.path) }
      : {}),
    ...(buckets.query.size ? { query: Object.fromEntries(buckets.query) } : {}),
    ...(buckets.header.size
      ? { headers: Object.fromEntries(buckets.header) }
      : {}),
    ...(buckets.cookie.size
      ? { cookies: Object.fromEntries(buckets.cookie) }
      : {}),
    ...(contentType
      ? {
          content_type: contentType,
          body: starter(bodySchema, source, requiredInputs, "body"),
        }
      : {}),
    inputs_to_review: [...requiredInputs],
  };
}

/** Preserve the operation, path-level parameters, referenced components and its actual method. */
export function operationSchemaExtract(
  endpoint: DownloadableOperation,
  document: object,
) {
  const source = record(document);
  return {
    openapi: typeof source.openapi === "string" ? source.openapi : "3.1.0",
    info: {
      title: `Luminovia – ${endpoint.method.toUpperCase()} ${endpoint.path}`,
      version: "1",
    },
    paths:
      endpoint.section === "paths"
        ? {
            [endpoint.path]: {
              ...endpoint.metadata,
              [endpoint.method]: endpoint.operation,
            },
          }
        : {},
    ...(endpoint.section === "webhooks"
      ? {
          webhooks: {
            [endpoint.path]: {
              ...endpoint.metadata,
              [endpoint.method]: endpoint.operation,
            },
          },
        }
      : {}),
    ...(source.components ? { components: source.components } : {}),
    ...(source.security ? { security: source.security } : {}),
    ...(source.servers ? { servers: source.servers } : {}),
  };
}
