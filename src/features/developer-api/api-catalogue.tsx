/** Browse a bounded page of documented operations in the current edition. */
import { DismissiblePanel } from "../../components/dismissible-panel";
import { lazy, Suspense, useId, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useSearchParams } from "react-router-dom";
import { Button } from "../../components/ui/button";
import { Field } from "../../components/common";
import { saveBlob } from "../../lib/blob-download";
import {
  httpMethods,
  isHttpMethod,
  operationSearch,
  readOperationLink,
  type HttpMethod,
} from "./operation-link";
import type { ExplorerRequest } from "./request-boundary";
import {
  operationRequestTemplate,
  operationSchemaExtract,
  type DownloadableOperation,
} from "./operation-template";

const SwaggerView = lazy(() =>
  import("./swagger-view").then(({ SwaggerView }) => ({
    default: SwaggerView,
  })),
);

export type ApiDocument = {
  paths: Record<string, unknown>;
  components?: Record<string, unknown>;
  webhooks?: Record<string, unknown>;
};

const pageSize = 24;

/** Use the documented method and path, never a search term, as the selection key. */
function templateKey(operation: DownloadableOperation) {
  return `${operation.section}:${operation.method}:${operation.path}`;
}

/** Count and filter individual HTTP operations, including multiple methods on one path. */
function indexOperations(
  entriesByPath: Record<string, unknown>,
  section: "paths" | "webhooks",
) {
  return Object.entries(entriesByPath).flatMap(([path, value]) => {
    if (!value || typeof value !== "object") return [];
    const entries = Object.entries(value);
    const metadata = Object.fromEntries(
      entries.filter(([key]) => !isHttpMethod(key)),
    );
    return entries.flatMap(([method, operation]) => {
      if (!isHttpMethod(method) || !operation || typeof operation !== "object")
        return [];
      const { operationId, summary, tags } = operation;
      const text = [
        path,
        method,
        operationId,
        summary,
        ...(Array.isArray(tags) ? tags : []),
      ]
        .filter((part): part is string => typeof part === "string")
        .join(" ")
        .toLowerCase();
      const rpcPost = method === "post" && path.startsWith("/rest/v1/rpc/");
      return [{ section, path, method, operation, metadata, text, rpcPost }];
    });
  });
}

export function ApiCatalogue({
  document,
  supportedSubmitMethods,
  requestInterceptor,
}: {
  document: ApiDocument;
  supportedSubmitMethods: readonly string[];
  requestInterceptor: (request: ExplorerRequest) => Promise<ExplorerRequest>;
}) {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  const searchId = useId();
  const templateId = useId();
  const searchInput = useRef<HTMLInputElement>(null);
  const [params, setParams] = useSearchParams();
  const linkedOperation = readOperationLink(params.get("operation"));
  const linkedPath = linkedOperation?.path;
  const linkedMethod = linkedOperation?.method;
  const [search, setSearch] = useState("");
  const [filter, setFilter] = useState("");
  const [methodSelection, setMethod] = useState<HttpMethod | "all">("all");
  const [queryVerb, setQueryVerb] = useState<HttpMethod>();
  const method = linkedMethod ?? queryVerb ?? methodSelection;
  const [page, setPage] = useState(0);
  const [templateSelection, setTemplateSelection] = useState("");
  const operations = useMemo(
    () =>
      [
        ...indexOperations(document.paths, "paths"),
        ...indexOperations(document.webhooks ?? {}, "webhooks"),
      ].sort((left, right) => Number(left.rpcPost) - Number(right.rpcPost)),
    [document],
  );
  const availableMethods = useMemo(
    () => new Set(operations.map(({ method }) => method)),
    [operations],
  );
  const matches = useMemo(() => {
    if (linkedPath)
      return operations.filter(
        ({ section, path, method }) =>
          section === "paths" && path === linkedPath && method === linkedMethod,
      );
    if (!filter) return operations;
    const terms = filter.split(/\s+/);
    return operations.filter(({ text }) =>
      terms.every((term) => text.includes(term)),
    );
  }, [operations, filter, linkedPath, linkedMethod]);
  const counts = useMemo(() => {
    const totals = new Map<HttpMethod, number>();
    for (const { method } of matches)
      totals.set(method, (totals.get(method) ?? 0) + 1);
    return totals;
  }, [matches]);
  const filtered = useMemo(
    () =>
      method === "all"
        ? matches
        : matches.filter((item) => item.method === method),
    [matches, method],
  );
  const lastPage = Math.max(0, Math.ceil(filtered.length / pageSize) - 1);
  const currentPage = Math.min(page, lastPage);
  const start = currentPage * pageSize;
  const selected = filtered.length === 1 ? filtered[0] : undefined;
  const visibleOperations = filtered.slice(start, start + pageSize);
  const template =
    selected ??
    visibleOperations.find((item) => templateKey(item) === templateSelection);
  const share = selected?.section === "paths" ? operationSearch(selected) : "";
  // Only specification paths can enter share URLs. Searches and form values stay local.
  const shareable = Boolean(
    share && readOperationLink(new URLSearchParams(share).get("operation")),
  );
  const spec = useMemo(() => {
    const sections = {
      paths: new Map<string, Record<string, unknown>>(),
      webhooks: new Map<string, Record<string, unknown>>(),
    };
    for (const { section, path, method, operation, metadata } of filtered.slice(
      start,
      start + pageSize,
    )) {
      const items = sections[section];
      const item = items.get(path) ?? { ...metadata };
      item[method] = operation;
      items.set(path, item);
    }
    return {
      ...document,
      paths: Object.fromEntries(sections.paths),
      webhooks: sections.webhooks.size
        ? Object.fromEntries(sections.webhooks)
        : undefined,
    };
  }, [document, filtered, start]);

  function clearLink() {
    if (!params.has("operation")) return;
    const next = new URLSearchParams(params);
    next.delete("operation");
    setParams(next, { replace: true });
  }

  function clearFilters() {
    setFilter("");
    setSearch("");
    setQueryVerb(undefined);
    setMethod("all");
    setPage(0);
    clearLink();
    searchInput.current?.focus();
  }

  function downloadOperation(format: "request" | "openapi") {
    if (!template) return;
    const value =
      format === "request"
        ? operationRequestTemplate(template, document)
        : operationSchemaExtract(template, document);
    const name = template.path
      .replace(/[^\w-]+/g, "-")
      .replace(/^-|-$/g, "")
      .slice(0, 100);
    saveBlob(
      new Blob([JSON.stringify(value, null, 2) + "\n"], {
        type: "application/json",
      }),
      `luminovia-${template.method}-${name || "operation"}.${format}.json`,
    );
  }

  return (
    <section
      className="api-explorer"
      aria-label={de ? "API-Katalog" : "API catalogue"}
    >
      <form
        className="api-explorer-search"
        onSubmit={(event) => {
          event.preventDefault();
          const terms = search.trim().split(/\s+/);
          const first = terms[0].toLowerCase();
          const verb = isHttpMethod(first) ? first : undefined;
          const query = (verb ? terms.slice(1) : terms).join(" ");
          if (linkedOperation) setMethod("all");
          setQueryVerb(verb);
          setSearch(query);
          setFilter(query.toLowerCase());
          setPage(0);
          clearLink();
        }}
      >
        <Field
          id={searchId}
          label={de ? "Schnittstellen suchen" : "Search operations"}
        >
          <input
            ref={searchInput}
            type="search"
            value={search}
            maxLength={200}
            placeholder={
              de
                ? "Methode, Pfad, Name oder Kategorie"
                : "Method, path, name or tag"
            }
            onChange={(event) => setSearch(event.currentTarget.value)}
          />
        </Field>
        <Button type="submit" variant="secondary">
          {de ? "Suchen" : "Search"}
        </Button>
        {(filter || method !== "all" || linkedOperation) && (
          <Button type="button" variant="ghost" onClick={clearFilters}>
            {de ? "Suche und Filter zurücksetzen" : "Clear search and filters"}
          </Button>
        )}
      </form>
      {linkedOperation && (
        <p className="api-linked-operation">
          {de ? "Direktlink" : "Direct link"}{" "}
          <code>{`${linkedMethod?.toUpperCase()} ${linkedPath}`}</code>
        </p>
      )}
      {!linkedOperation && (
        <DismissiblePanel className="api-method-options">
          <summary>
            {de ? "Nach HTTP-Methode filtern" : "Filter by HTTP method"}
            {method !== "all" && ` · ${method.toUpperCase()}`}
          </summary>
          <div
            className="api-method-filter"
            role="group"
            aria-label={de ? "HTTP-Methoden" : "HTTP methods"}
          >
            {(
              [
                "all",
                ...httpMethods.filter((value) => availableMethods.has(value)),
              ] as const
            ).map((value) => (
              <Button
                key={value}
                type="button"
                variant={method === value ? "default" : "secondary"}
                aria-pressed={method === value}
                onClick={() => {
                  setQueryVerb(undefined);
                  setMethod(value);
                  setPage(0);
                }}
              >
                {value === "all" ? (de ? "Alle" : "All") : value.toUpperCase()}{" "}
                <span>
                  {(value === "all"
                    ? matches.length
                    : (counts.get(value) ?? 0)
                  ).toLocaleString(i18n.language)}
                </span>
              </Button>
            ))}
          </div>
        </DismissiblePanel>
      )}
      {filtered.length > 0 ? (
        <>
          <div className="api-catalogue-pagination">
            <p role="status">
              {de
                ? `Operationen ${start + 1}–${Math.min(start + pageSize, filtered.length)} von ${filtered.length}`
                : `Operations ${start + 1}–${Math.min(start + pageSize, filtered.length)} of ${filtered.length}`}
            </p>
            {lastPage > 0 && (
              <div className="api-doc-actions">
                <Button
                  variant="secondary"
                  disabled={currentPage === 0}
                  onClick={() => setPage(currentPage - 1)}
                >
                  {de ? "Vorherige Seite" : "Previous page"}
                </Button>
                <Button
                  variant="secondary"
                  disabled={currentPage === lastPage}
                  onClick={() => setPage(currentPage + 1)}
                >
                  {de ? "Nächste Seite" : "Next page"}
                </Button>
              </div>
            )}
            {!linkedOperation && shareable && (
              <Button asChild variant="secondary">
                <Link to={share}>
                  {de ? "Direktlink zur Operation" : "Direct link to operation"}
                </Link>
              </Button>
            )}
          </div>
          <details
            className="api-method-options"
            open={selected ? true : undefined}
          >
            <summary>
              {de
                ? "JSON-Schema und Anfragevorlage"
                : "JSON schema and request template"}
            </summary>
            {!selected && (
              <Field
                id={templateId}
                label={
                  de ? "Operation für den Download" : "Operation for download"
                }
              >
                <select
                  value={template ? templateKey(template) : ""}
                  onChange={(event) => setTemplateSelection(event.target.value)}
                >
                  <option value="">
                    {de ? "Operation auswählen" : "Choose operation"}
                  </option>
                  {visibleOperations.map((item) => (
                    <option key={templateKey(item)} value={templateKey(item)}>
                      {item.method.toUpperCase()} {item.path}
                    </option>
                  ))}
                </select>
              </Field>
            )}
            <p className="muted">
              {de
                ? "Die Anfragevorlage markiert Eingaben zum Ersetzen. Das OpenAPI-Schema enthält die Originalregeln der Operation."
                : "The request template marks inputs to replace. The OpenAPI schema contains the operation’s original rules."}
            </p>
            <div className="api-doc-actions">
              <Button
                type="button"
                variant="secondary"
                disabled={!template}
                onClick={() => downloadOperation("request")}
              >
                {de
                  ? "Anfragevorlage herunterladen"
                  : "Download request template"}
              </Button>
              <Button
                type="button"
                variant="secondary"
                disabled={!template}
                onClick={() => downloadOperation("openapi")}
              >
                {de
                  ? "Operationsschema herunterladen"
                  : "Download operation schema"}
              </Button>
            </div>
          </details>
          <Suspense
            fallback={
              <p role="status">
                {de ? "Swagger UI wird geladen …" : "Loading Swagger UI …"}
              </p>
            }
          >
            <SwaggerView
              spec={spec}
              supportedSubmitMethods={supportedSubmitMethods}
              requestInterceptor={requestInterceptor}
            />
          </Suspense>
        </>
      ) : (
        <p role="status">
          {linkedOperation
            ? de
              ? "Diese Operation steht im aktuellen Katalog nicht zur Verfügung."
              : "This operation is unavailable in the current catalogue."
            : de
              ? "Keine passende Schnittstelle gefunden."
              : "No matching operations found."}
        </p>
      )}
    </section>
  );
}
