/** Assignment and Grade Services endpoints for an opted-in tool deployment. */
import { boundedBytes, RequestBodyTooLarge } from "../_shared/bounded-body.ts";

const prefix = "https://purl.imsglobal.org/spec/lti-ags/scope/";
export const agsScopes = [
  prefix + "lineitem",
  prefix + "lineitem.readonly",
  prefix + "result.readonly",
  prefix + "score",
];

const lineMedia = "application/vnd.ims.lis.v2.lineitem+json";
const listMedia = "application/vnd.ims.lis.v2.lineitemcontainer+json";
const resultMedia = "application/vnd.ims.lis.v2.resultcontainer+json";
const scoreMedia = "application/vnd.ims.lis.v1.score+json";
const id = "[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}";
const uuid = new RegExp(`^${id}$`, "i");
const route = new RegExp(
  `^/learning-lti/ags/(${id})/lineitems(?:/(${id})(?:/(scores|results))?)?$`,
  "i",
);
const utf8 = new TextDecoder("utf-8", { fatal: true });

type JsonObject = Record<string, unknown>;
type ServiceResponse = { data: unknown; code?: string };
export type AgsBackend = (
  deployment: string,
  token: string,
  action: string,
  item: string | null,
  input: JsonObject,
  query?: [string, string][],
  canonical?: string,
) => Promise<ServiceResponse>;

const object = (value: unknown): value is JsonObject =>
  !!value && typeof value === "object" && !Array.isArray(value);

function content(
  status: number,
  value: unknown,
  type = "application/json",
  extra: HeadersInit = {},
) {
  const headers = new Headers(extra);
  headers.set("Cache-Control", "no-store");
  headers.set("X-Content-Type-Options", "nosniff");
  headers.set("Referrer-Policy", "no-referrer");
  if (status !== 204) headers.set("Content-Type", type);
  return new Response(status === 204 ? null : JSON.stringify(value), {
    status,
    headers,
  });
}

const requiredError = () =>
  content(401, { error: "invalid_token" }, undefined, {
    "WWW-Authenticate": "Bearer",
  });

const scopedUrl = (base: string, deployment: string) =>
  `${base}/ags/${deployment}/lineitems`;

/** Advertise endpoints and scopes only when this deployment has enabled the service. */
export function agsClaims(
  base: string,
  launch: {
    id: string;
    ags_enabled?: boolean;
    ags_lineitem?: string;
    registration_scopes?: string[];
  },
) {
  if (!launch.ags_enabled) return {};
  const scope = launch.registration_scopes
    ? agsScopes.filter((service) =>
      launch.registration_scopes?.includes(service)
    )
    : agsScopes;
  if (!scope.length) return {};
  const lineitems = scopedUrl(base, launch.id);
  return {
    "https://purl.imsglobal.org/spec/lti-ags/claim/endpoint": {
      scope,
      lineitems,
      ...(launch.ags_lineitem
        ? { lineitem: `${lineitems}/${launch.ags_lineitem}` }
        : {}),
    },
  };
}

export function createAgsRoute(
  base: string,
  service: AgsBackend,
  nativeQuery = false,
) {
  return async (request: Request, path: string) => {
    const match = route.exec(path);
    if (!match) return null;
    const [, deployment, item, subpath] = match.map((part) =>
      part?.toLowerCase()
    );
    const method = request.method;
    const action = subpath === "scores"
      ? (method === "POST" ? "score" : null)
      : subpath === "results"
      ? (method === "GET" ? "results" : null)
      : item
      ? ({ GET: "read", PUT: "update", DELETE: "delete" } as Record<
        string,
        string
      >)[method]
      : ({ GET: "list", POST: "create" } as Record<string, string>)[method];
    if (!action) {
      const allow = subpath === "scores"
        ? "POST"
        : subpath === "results"
        ? "GET"
        : item
        ? "GET, PUT, DELETE"
        : "GET, POST";
      return content(405, { error: "method_not_allowed" }, undefined, {
        Allow: allow,
      });
    }
    const credential = /^Bearer ([0-9a-f]{64})$/i.exec(
      request.headers.get("authorization") ?? "",
    )?.[1];
    if (!credential) return requiredError();

    const collection = scopedUrl(base, deployment);
    const canonical = item ? `${collection}/${item}` : collection;
    let input: JsonObject = {};
    let query: [string, string][] | undefined;
    if (action === "list" || action === "results") {
      if (nativeQuery) {
        query = [...new URL(request.url).searchParams.entries()]
          .map(([key, value]) => [key, value] as [string, string]);
      } else {
        const { readInput } = await import("./ags-legacy.ts");
        const parsed = readInput(new URL(request.url), action === "results", uuid);
        if (parsed === null) return content(400, { error: "invalid_request" });
        input = parsed;
      }
    } else if (
      action === "create" || action === "update" || action === "score"
    ) {
      const type = request.headers.get("content-type")?.split(";", 1)[0].trim()
        .toLowerCase();
      if (type !== (action === "score" ? scoreMedia : lineMedia)) {
        return content(415, { error: "unsupported_media_type" });
      }
      try {
        const json: unknown = JSON.parse(
          utf8.decode(await boundedBytes(request, 8192)),
        );
        // The native writer checks IDs, timestamps and the route-bound item URL.
        if (!object(json) || (!nativeQuery &&
          !(await import("./ags-legacy.ts")).checkedBody(action, json, canonical, uuid))) {
          return content(400, { error: "invalid_request" });
        }
        input = json;
      } catch (error) {
        return content(error instanceof RequestBodyTooLarge ? 413 : 400, {
          error: "invalid_request",
        });
      }
    }

    const result = await service(
      deployment,
      credential,
      action,
      item ?? null,
      input,
      query,
      nativeQuery && (action === "create" || action === "update") ? canonical : undefined,
    );
    if (result.code) {
      if (result.code === "42501") return requiredError();
      if (result.code === "PT404") return content(404, { error: "not_found" });
      if (result.code.startsWith("22") || result.code === "23514") {
        return content(400, { error: "invalid_request" });
      }
      return content(503, { error: "temporarily_unavailable" });
    }
    if (action === "score" || action === "delete") return content(204, null);
    if (action === "list" || action === "results") {
      let records = result.data;
      let next: unknown;
      if (nativeQuery) {
        if (!object(records) || !object(records.input)) {
          return content(503, { error: "temporarily_unavailable" });
        }
        input = records.input;
        next = records.next_after;
        records = records.rows;
      }
      const limit = Number(input.limit ?? 100);
      const cursorKey = action === "results" ? "userId" : "id";
      if (
        !Number.isInteger(limit) || limit < 1 || limit > 200 ||
        !Array.isArray(records) || !records.every((row) =>
          object(row) && typeof row[cursorKey] === "string" &&
          uuid.test(row[cursorKey])
        )
      ) {
        return content(503, { error: "temporarily_unavailable" });
      }
      let page: JsonObject[] = records;
      if (!nativeQuery) {
        const { legacyPage } = await import("./ags-legacy.ts");
        ({ page, next } = legacyPage(records, limit, cursorKey));
      }
      if (
        page.length > limit || (next !== null &&
          (typeof next !== "string" || !uuid.test(next) ||
            page.length !== limit || next !== page.at(-1)?.[cursorKey]))
      ) return content(503, { error: "temporarily_unavailable" });
      const url = new URL(
        action === "results" ? `${canonical}/results` : canonical,
      );
      const rows = action === "results"
        ? page.map((row) => ({
          ...row,
          id: `${url.href}/${row.userId}`,
          scoreOf: canonical,
        }))
        : page.map((row) => ({ ...row, id: `${collection}/${row.id}` }));
      const link: Record<string, string> = {};
      if (typeof next === "string") {
        for (const [key, value] of Object.entries(input)) {
          url.searchParams.set(key, String(value));
        }
        url.searchParams.set("after", next);
        link.Link = `<${url.href}>; rel="next"`;
      }
      return content(
        200,
        rows,
        action === "results" ? resultMedia : listMedia,
        link,
      );
    }
    if (
      !object(result.data) || typeof result.data.id !== "string" ||
      !uuid.test(result.data.id)
    ) {
      return content(503, { error: "temporarily_unavailable" });
    }
    const location = `${collection}/${result.data.id}`;
    return content(
      action === "create" ? 201 : 200,
      {
        ...result.data,
        id: location,
      },
      lineMedia,
      action === "create" ? { Location: location } : {},
    );
  };
}
