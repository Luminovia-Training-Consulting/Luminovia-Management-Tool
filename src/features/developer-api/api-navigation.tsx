/** Keep API documentation and downloads together without adding cards to the help header. */
import { useTranslation } from "react-i18next";
import { Link, useLocation } from "react-router-dom";
import { PageHeading } from "../../components/common";
import { SectionLink } from "../../components/section-card";
import { Button } from "../../components/ui/button";
import { portalInternalEdition } from "../../lib/installation-brand";
import { operationSearch, readOperationLink } from "./operation-link";
import { portalHttpAliasPrefix } from "./portal-http-contract";
import "./explorer.css";

/** Present API actions on their own page for the current edition. */
export function ApiToolsPage() {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  const title = de ? "API & Integrationen" : "API & integrations";
  const documentation = de ? "API-Dokumentation" : "API documentation";
  return (
    <>
      <PageHeading
        title={title}
        tone="blue"
        description={
          de
            ? "Schnittstellen nachschlagen, dokumentierte Anfragen testen und Spezifikationen herunterladen."
            : "Look up operations, try documented requests and download specifications."
        }
      />
      <nav className="section-navigation" aria-label={title}>
        <SectionLink
          className="tone-card"
          data-tone="blue"
          to="/api/docs"
          title={documentation}
          description={
            de
              ? "Dokumentierte Operationen durchsuchen und mit deinem Portal-Konto testen."
              : "Browse documented operations and try requests with your portal account."
          }
        />
        <SectionLink
          className="tone-card"
          data-tone="violet"
          to="/api/swagger"
          title="Swagger UI"
          description={
            de
              ? "Parameter, Beispiele und Antwortformate in der Referenz nachlesen."
              : "Look up parameters, examples and response formats in the read-only reference."
          }
        />
        <SectionLink
          className="tone-card"
          data-tone="mint"
          to="/api/openapi.json"
          title="OpenAPI JSON"
          description={
            de
              ? "Die vollständige Spezifikation für deine Werkzeuge herunterladen."
              : "Download the complete specification for your tools."
          }
          reloadDocument
          download
        />
      </nav>
      <section className="panel tone-card api-quick-start" data-tone="mint">
        <div>
          <h2>{de ? "Dein erster API-Aufruf" : "Your first API request"}</h2>
          <p>
            {de
              ? "Rufe deine eigenen Einstellungen ab. Öffne das Beispiel und aktiviere Anfragen mit deinem Konto, wenn du den Lesezugriff testen möchtest."
              : "Read your own settings. Open the example and enable requests with your account when you want to test the read."}
          </p>
        </div>
        <Button asChild>
          <Link
            to={{
              pathname: "/api/docs",
              search: operationSearch({
                method: "get",
                path:
                  portalHttpAliasPrefix +
                  (portalInternalEdition
                    ? "ui_preferences"
                    : "academy_personal_settings"),
              }),
            }}
          >
            {de ? "Beispiel öffnen" : "Open example"}
          </Link>
        </Button>
      </section>
      {!portalInternalEdition && (
        <section className="panel api-downloads">
          <h2>{de ? "Dateien für Integrationen" : "Integration downloads"}</h2>
          <div className="api-doc-actions">
            <ApiDownloads />
          </div>
        </section>
      )}
    </>
  );
}

/** Preserve direct links among the detail views and the machine-readable specification. */
export function ApiNavigation() {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  const { pathname, search } = useLocation();
  const swagger = pathname === "/api/swagger";
  const linkedOperation = readOperationLink(
    new URLSearchParams(search).get("operation"),
  );
  return (
    <nav
      className="api-doc-actions api-detail-navigation"
      aria-label={de ? "API & Integrationen" : "API & integrations"}
    >
      <Button asChild variant="ghost">
        <Link to="/api">
          {de ? "API & Integrationen" : "API & integrations"}
        </Link>
      </Button>
      <Button asChild variant="ghost">
        <Link
          to={{
            pathname: swagger ? "/api/docs" : "/api/swagger",
            search: linkedOperation ? operationSearch(linkedOperation) : "",
          }}
        >
          {swagger
            ? de
              ? "API-Dokumentation"
              : "API documentation"
            : "Swagger UI"}
        </Link>
      </Button>
      <Button asChild variant="ghost">
        <a href="/api/openapi.json" download>
          OpenAPI JSON
        </a>
      </Button>
    </nav>
  );
}

/** Surface the same release-bound Academy downloads in both API views. */
export function ApiDownloads() {
  const { i18n } = useTranslation();
  return (
    <>
      <Button asChild variant="secondary">
        <a href="/api/workflows.json" download>
          {i18n.language.startsWith("de")
            ? "Geschäftsabläufe (JSON)"
            : "Business workflows (JSON)"}
        </a>
      </Button>
      <Button asChild variant="secondary">
        <a href="/api/client.ts" download>
          TypeScript
        </a>
      </Button>
      <Button asChild variant="secondary">
        <a href="/api/client.py" download>
          Python
        </a>
      </Button>
    </>
  );
}
