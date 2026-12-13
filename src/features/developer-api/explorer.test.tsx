/** Verify documented discovery and opt-in using fictional sessions and catalogue fixtures. */
import { cleanup, render, screen, within } from "@testing-library/react";
import { internalInstallationBrand } from "../../lib/installation-brand";
import { internalExplorerDocument } from "./contract";
import { internalExplorerPath } from "./catalogue-url";
import { type ReactElement } from "react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { AcademyApiExplorer } from "./academy-explorer";
import { ApiExplorer } from "./portal-explorer";
import { ApiCatalogue } from "./api-catalogue";
import { ApiNavigation, ApiToolsPage } from "./api-navigation";
import { operationSearch } from "./operation-link";
import { portalHttpAliasPrefix } from "./portal-http-contract";
import type { ExplorerRequest } from "./request-boundary";

const fake = vi.hoisted(() => ({
  actor: "academy-user" as string | null,
  language: "en",
  getSession: vi.fn(),
  swagger: vi.fn(),
}));
vi.mock("../../lib/installation-brand", async (load) => {
  const source = await load<typeof import("../../lib/installation-brand")>();
  return {
    ...source,
    installationBrand: {
      ...source.internalInstallationBrand,
      edition: "customer-self-hosted",
      installationId: "b2656a34-5f19-460d-8e8b-d90b33c5dca2",
      name: "Fictional training academy",
    },
  };
});
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: fake.actor && { user: { id: fake.actor } } }),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ auth: { getSession: fake.getSession } }),
}));
vi.mock("./swagger-view", () => ({
  SwaggerView: (props: unknown) => {
    fake.swagger(props);
    return <div aria-label="Swagger" />;
  },
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
    i18n: { language: fake.language },
  }),
}));

const backend = "https://academy.example.invalid/backend";
const workspace = {
  url: `${backend}/rest/v1/rpc/course_workspace`,
  method: "POST",
};
const session = {
  data: { session: { user: { id: "academy-user" }, access_token: "fixture" } },
};
const latest = () =>
  fake.swagger.mock.lastCall?.[0] as {
    spec: {
      info: { title: string };
      paths: Record<string, unknown>;
      webhooks?: Record<string, unknown>;
      components: Record<string, unknown>;
    };
    supportedSubmitMethods: string[];
    requestInterceptor: (request: ExplorerRequest) => Promise<ExplorerRequest>;
  };

async function show(element: ReactElement) {
  const view = render(<MemoryRouter>{element}</MemoryRouter>);
  await screen.findByLabelText("Swagger");
  return view;
}

beforeEach(() => {
  fake.actor = "academy-user";
  fake.language = "en";
  fake.swagger.mockClear();
  fake.getSession.mockReset().mockResolvedValue(session);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url) => {
      expect(url).toBe(internalExplorerPath);
      return new Response(
        JSON.stringify(
          internalExplorerDocument(backend, internalInstallationBrand),
        ),
      );
    }),
  );
  vi.stubEnv("VITE_SUPABASE_URL", backend);
  vi.stubEnv("VITE_SUPABASE_PUBLISHABLE_KEY", "fictional-publishable");
});
afterEach(() => {
  cleanup();
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

it("shows the academy RPCs and full JSON download, with live requests off until approved", async () => {
  const user = userEvent.setup();
  await show(<AcademyApiExplorer />);
  expect(latest().spec.info.title).toBe("Fictional training academy API");
  expect(
    Object.keys(latest().spec.paths).every(
      (path) =>
        path.startsWith("/rest/v1/rpc/") ||
        path.startsWith("/functions/v1/portal-api/v1/"),
    ),
  ).toBe(true);
  expect(
    screen.getByRole("link", { name: /^OpenAPI JSON(?: |$)/ }),
  ).toHaveAttribute("href", "/api/openapi.json");
  for (const [name, href] of [
    ["Business workflows (JSON)", "/api/workflows.json"],
    ["TypeScript", "/api/client.ts"],
    ["Python", "/api/client.py"],
  ]) {
    const link = screen.getByRole("link", { name });
    expect(link).toHaveAttribute("href", href);
    expect(link).toHaveAttribute("download");
  }
  expect(latest().supportedSubmitMethods).toEqual([]);
  await expect(latest().requestInterceptor(workspace)).rejects.toThrow(
    "api_session_required",
  );
  expect(fake.getSession).not.toHaveBeenCalled();
  await user.click(
    screen.getByRole("button", { name: "Authorize with my account" }),
  );
  expect(
    screen.getByRole("button", { name: "Disable requests" }),
  ).toHaveAttribute("aria-pressed", "true");
  expect(latest().supportedSubmitMethods).toEqual([
    "get",
    "post",
    "patch",
    "put",
    "delete",
  ]);
  for (const operation of [
    "job_discovery",
    "finance_earnings",
    "invoice_payment_ledger",
  ]) {
    const url = `${backend}/rest/v1/rpc/${operation}`;
    expect(latest().spec.paths).not.toHaveProperty(
      new URL(url).pathname.replace("/backend", ""),
    );
    await expect(
      latest().requestInterceptor({ url, method: "POST" }),
    ).rejects.toThrow("api_request_destination_denied");
  }
  expect(fake.getSession).not.toHaveBeenCalled();
  await expect(latest().requestInterceptor(workspace)).resolves.toMatchObject({
    headers: { Authorization: "Bearer fixture" },
  });
});

it("stops a pending authorisation when requests are disabled and clears opt-in on account changes", async () => {
  const user = userEvent.setup();
  const view = await show(<AcademyApiExplorer />);
  await user.click(
    screen.getByRole("button", { name: "Authorize with my account" }),
  );
  let resolve: (value: typeof session) => void = () => undefined;
  fake.getSession.mockImplementationOnce(
    () =>
      new Promise((confirmed) => {
        resolve = confirmed;
      }),
  );
  const interceptor = latest().requestInterceptor;
  const rejected = expect(interceptor(workspace)).rejects.toThrow(
    "api_session_required",
  );
  await user.click(screen.getByRole("button", { name: "Disable requests" }));
  await user.click(
    screen.getByRole("button", { name: "Authorize with my account" }),
  );
  resolve(session);
  await rejected;
  fake.actor = "another-academy-user";
  view.rerender(
    <MemoryRouter>
      <AcademyApiExplorer />
    </MemoryRouter>,
  );
  expect(latest().supportedSubmitMethods).toEqual([]);
  fake.actor = "academy-user";
  view.rerender(
    <MemoryRouter>
      <AcademyApiExplorer />
    </MemoryRouter>,
  );
  expect(latest().supportedSubmitMethods).toEqual([]);
});

it("preserves the internal explorer catalogue and interactive methods", async () => {
  const user = userEvent.setup();
  await show(<ApiExplorer />);
  expect(latest().spec.info.title).toBe("Luminovia Portal API");
  expect(
    screen.queryByRole("link", { name: "Business workflows (JSON)" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("link", { name: "TypeScript" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("link", { name: "Python" }),
  ).not.toBeInTheDocument();
  await user.type(
    screen.getByRole("searchbox"),
    "GET /functions/v1/accounts/v1/me{Enter}",
  );
  expect(latest().spec.paths).toHaveProperty("/functions/v1/accounts/v1/me");
  await user.click(
    screen.getByRole("button", { name: "Authorize with my account" }),
  );
  expect(latest().supportedSubmitMethods).toEqual([
    "get",
    "post",
    "patch",
    "put",
    "delete",
  ]);
});

it("filters operations by method and path without changing the downloaded catalogue", async () => {
  const user = userEvent.setup();
  await show(<ApiExplorer />);
  const search = screen.getByRole("searchbox", { name: "Search operations" });
  await user.type(search, "GET /functions/v1/accounts/v1/me{Enter}");
  expect(Object.keys(latest().spec.paths)).toEqual([
    "/functions/v1/accounts/v1/me",
  ]);
  expect(
    Object.keys(latest().spec.paths["/functions/v1/accounts/v1/me"] as object),
  ).toEqual(["get"]);
  expect(
    screen.getByRole("link", { name: /^OpenAPI JSON(?: |$)/ }),
  ).toHaveAttribute("href", "/api/openapi.json");
  expect(latest().supportedSubmitMethods).toEqual([]);
});

it.each([
  ["GET", "course_workspace"],
  ["PUT", "save_ui_preferences"],
  ["DELETE", "delete_forum_post"],
] as const)(
  "filters the live catalogue to its %s gateway operation",
  async (method, operation) => {
    const user = userEvent.setup();
    await show(<ApiExplorer />);
    const path = "/functions/v1/portal-api/v1/" + operation;
    const search = screen.getByRole("searchbox", { name: "Search operations" });
    await user.type(search, `${method} ${path}{Enter}`);
    const paths = Object.entries(latest().spec.paths);
    expect(latest().spec.paths).toHaveProperty(path);
    for (const [candidate, operations] of paths) {
      expect(candidate.startsWith(path)).toBe(true);
      expect(Object.keys(operations as object)).toEqual([method.toLowerCase()]);
    }
  },
);

it("keeps referenced article schemas when filtering PUT while suppressing credential schemes", async () => {
  const user = userEvent.setup();
  await show(<ApiExplorer />);
  const path = "/functions/v1/portal-api/v1/save_wiki_page";
  await user.type(
    screen.getByRole("searchbox", { name: "Search operations" }),
    `PUT ${path}{Enter}`,
  );
  expect(latest().spec.paths[path]).toMatchObject({
    put: {
      requestBody: {
        content: {
          "application/json": {
            schema: {
              allOf: expect.arrayContaining([
                expect.objectContaining({
                  properties: expect.objectContaining({
                    p_content: {
                      $ref: "#/components/schemas/KnowledgeDocument",
                    },
                  }),
                }),
              ]),
            },
          },
        },
      },
    },
  });
  expect(Object.keys(latest().spec.components)).toEqual(["schemas"]);
  expect(latest().spec.components.schemas).toHaveProperty("KnowledgeDocument");
});

it("provides a German empty state and restores the search focus when clearing it", async () => {
  fake.language = "de";
  const user = userEvent.setup();
  await show(<AcademyApiExplorer />);
  const search = screen.getByRole("searchbox", {
    name: "Schnittstellen suchen",
  });
  await user.type(search, "no-such-academy-endpoint{Enter}");
  expect(
    screen.getByText("Keine passende Schnittstelle gefunden."),
  ).toBeVisible();
  expect(screen.queryByLabelText("Swagger")).not.toBeInTheDocument();
  await user.click(
    screen.getByRole("button", { name: "Suche und Filter zurücksetzen" }),
  );
  expect(search).toHaveFocus();
  expect(search).toHaveValue("");
  expect(screen.getByLabelText("Swagger")).toBeVisible();
});

it("keeps large catalogues bounded and searches beyond the visible page", async () => {
  const user = userEvent.setup();
  await show(<ApiExplorer />);
  const first = Object.keys(latest().spec.paths);
  expect(first.length).toBeLessThanOrEqual(24);
  expect(screen.getByText(/^Operations 1–24 of /)).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Next page" }));
  expect(screen.getByText(/^Operations 25–48 of /)).toBeVisible();
  expect(Object.keys(latest().spec.paths)).not.toEqual(first);
  await user.type(
    screen.getByRole("searchbox"),
    "GET /functions/v1/portal-api/v1/course_workspace{Enter}",
  );
  expect(latest().spec.paths).toHaveProperty(
    "/functions/v1/portal-api/v1/course_workspace",
  );
  expect(
    screen.queryByRole("button", { name: "Previous page" }),
  ).not.toBeInTheDocument();
  expect(
    screen.getByRole("link", { name: /^Swagger UI(?: |$)/ }),
  ).toHaveAttribute("href", "/api/swagger");
});

it("ranks HTTP endpoints first and keeps per-method totals stable across pages", async () => {
  const operation = {};
  const compatibility = Object.fromEntries(
    Array.from({ length: 26 }, (_, index) => [
      `/rest/v1/rpc/legacy_${index}`,
      { post: operation },
    ]),
  );
  const user = userEvent.setup();
  await show(
    <ApiCatalogue
      document={{
        paths: {
          ...compatibility,
          "/documents": {
            get: operation,
            put: operation,
            patch: operation,
            delete: operation,
          },
          "/reports": { get: operation, head: operation },
          "/exports": { get: operation },
        },
        webhooks: { deliveryComplete: { post: operation } },
      }}
      supportedSubmitMethods={[]}
      requestInterceptor={async (request) => request}
    />,
  );
  await user.click(screen.getByText("Filter by HTTP method"));
  const choices = within(screen.getByRole("group", { name: "HTTP methods" }));
  const method = (name: string) => choices.getByRole("button", { name });
  expect(method("All 34")).toHaveAttribute("aria-pressed", "true");
  expect(method("POST 27")).toBeVisible();
  expect(method("GET 3")).toBeVisible();
  expect(method("PUT 1")).toBeVisible();
  expect(method("HEAD 1")).toBeVisible();
  expect(choices.queryByRole("button", { name: /OPTIONS/ })).toBeNull();
  expect(Object.keys(latest().spec.paths).slice(0, 3)).toEqual([
    "/documents",
    "/reports",
    "/exports",
  ]);
  await user.click(screen.getByRole("button", { name: "Next page" }));
  const methods = screen.getByText("Filter by HTTP method");
  expect(methods.closest("details")).not.toHaveAttribute("open");
  await user.click(methods);
  expect(method("POST 27")).toBeVisible();
  await user.click(method("PATCH 1"));
  expect(method("PATCH 1")).toHaveAttribute("aria-pressed", "true");
  expect(latest().spec.paths).toEqual({ "/documents": { patch: operation } });
  expect(screen.getByText("Operations 1–1 of 1")).toBeVisible();
  await user.click(method("POST 27"));
  expect(latest().spec.webhooks).toEqual({
    deliveryComplete: { post: operation },
  });
  const search = screen.getByRole("searchbox", { name: "Search operations" });
  await user.type(search, "GET /documents{Enter}");
  expect(methods.closest("details")).not.toHaveAttribute("open");
  await user.click(methods);
  expect(method("GET 1")).toHaveAttribute("aria-pressed", "true");
  expect(method("DELETE 1")).toBeVisible();
  expect(latest().spec.paths).toEqual({ "/documents": { get: operation } });
  await user.clear(search);
  await user.type(search, "POST /rest/v1/rpc/legacy_25{Enter}");
  expect(method("POST 1")).toHaveAttribute("aria-pressed", "true");
  expect(latest().spec.paths).toEqual({
    "/rest/v1/rpc/legacy_25": { post: operation },
  });
});

it("links the first read to its exact operation and keeps that context in the reference", async () => {
  fake.language = "de";
  const user = userEvent.setup();
  const path = `${portalHttpAliasPrefix}ui_preferences`;
  const search = operationSearch({ method: "get", path });
  render(
    <MemoryRouter initialEntries={["/api"]}>
      <Routes>
        <Route path="/api" element={<ApiToolsPage />} />
        <Route path="/api/docs" element={<ApiExplorer />} />
        <Route path="/api/swagger" element={<ApiNavigation />} />
      </Routes>
    </MemoryRouter>,
  );
  const example = screen.getByRole("link", { name: "Beispiel öffnen" });
  expect(example).toHaveAttribute("href", `/api/docs${search}`);
  await user.click(example);
  await screen.findByLabelText("Swagger");
  expect(Object.keys(latest().spec.paths)).toEqual([path]);
  expect(latest().spec.paths[path]).toHaveProperty("get");
  expect(latest().supportedSubmitMethods).toEqual([]);
  expect(fake.getSession).not.toHaveBeenCalled();
  const reference = screen.getByRole("link", { name: "Swagger UI" });
  expect(reference).toHaveAttribute("href", `/api/swagger${search}`);
  await user.click(reference);
  await user.click(screen.getByRole("link", { name: "API-Dokumentation" }));
  await screen.findByLabelText("Swagger");
  expect(Object.keys(latest().spec.paths)).toEqual([path]);
  expect(latest().supportedSubmitMethods).toEqual([]);
});

it("lets a plain search replace a typed verb and shares only the exact matching operation", async () => {
  const user = userEvent.setup();
  await show(
    <ApiCatalogue
      document={{
        paths: {
          "/reports": { get: {} },
          "/reports/export": { post: {} },
        },
      }}
      supportedSubmitMethods={[]}
      requestInterceptor={async (request) => request}
    />,
  );
  const search = screen.getByRole("searchbox", { name: "Search operations" });
  await user.type(search, "GET /reports{Enter}");
  expect(Object.keys(latest().spec.paths)).toEqual(["/reports"]);
  await user.clear(search);
  await user.type(search, "/reports/export{Enter}");
  expect(Object.keys(latest().spec.paths)).toEqual(["/reports/export"]);
  const link = screen.getByRole("link", { name: "Direct link to operation" });
  expect(link).toHaveAttribute(
    "href",
    `/${operationSearch({ method: "post", path: "/reports/export" })}`,
  );
  await user.click(link);
  expect(screen.getByText("POST /reports/export")).toBeVisible();
  await user.click(
    screen.getByRole("button", { name: "Clear search and filters" }),
  );
  expect(search).toHaveFocus();
  expect(Object.keys(latest().spec.paths)).toEqual([
    "/reports",
    "/reports/export",
  ]);
});

it("offers a way back when the linked operation does not exist in this edition", async () => {
  const user = userEvent.setup();
  render(
    <MemoryRouter
      initialEntries={[
        `/api/docs${operationSearch({ method: "get", path: "/documented-elsewhere" })}`,
      ]}
    >
      <AcademyApiExplorer />
    </MemoryRouter>,
  );
  expect(
    screen.getByText("This operation is unavailable in the current catalogue."),
  ).toBeVisible();
  await user.click(
    screen.getByRole("button", { name: "Clear search and filters" }),
  );
  await screen.findByLabelText("Swagger");
  expect(latest().supportedSubmitMethods).toEqual([]);
});
