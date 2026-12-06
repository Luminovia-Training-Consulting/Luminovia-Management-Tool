/** Keep API documentation and downloads together without adding cards to the help header. */
import { useTranslation } from "react-i18next";
import { Link, useLocation } from "react-router-dom";
import { PageHeading } from "../../components/common";
import { SectionLink } from "../../components/section-card";
import { Button } from "../../components/ui/button";
import { portalInternalEdition } from "../../lib/installation-brand";
import "./explorer.css";

/** Present API actions on their own page for the current edition. */
export function ApiToolsPage() {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  const title = de ? "API & Integrationen" : "API & integrations";
  const documentation = de ? "API-Dokumentation" : "API documentation";
  return (
    <>
      <PageHeading title={title} tone="blue" />
      <nav className="section-navigation" aria-label={title}>
        <SectionLink
          className="tone-card"
          data-tone="blue"
          to="/api/docs"
          title={documentation}
          description={
            de
              ? "Schnittstellen durchsuchen und mit deinem Konto testen."
              : "Browse endpoints and try requests with your account."
          }
        />
        <SectionLink
          className="tone-card"
          data-tone="violet"
          to="/api/swagger"
          title="Swagger UI"
          description={
            de
              ? "API-Referenz mit Parametern und Antworten ansehen."
              : "View the API reference, parameters and responses."
          }
        />
        <SectionLink
          className="tone-card"
          data-tone="mint"
          to="/api/openapi.json"
          title="OpenAPI JSON"
          description={
            de ? "Spezifikation herunterladen." : "Download the specification."
          }
          reloadDocument
          download
        />
      </nav>
      {!portalInternalEdition && (
        <div className="api-doc-actions">
          <ApiDownloads />
        </div>
      )}
    </>
  );
}

/** Preserve direct links among the detail views and the machine-readable specification. */
export function ApiNavigation() {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  const { pathname } = useLocation();
  const swagger = pathname === "/api/swagger";
  return (
    <nav
      className="api-doc-actions api-detail-navigation"
      aria-label={de ? "API & Integrationen" : "API & integrations"}
    >
      <Link to="/api">{de ? "API & Integrationen" : "API & integrations"}</Link>
      <Link to={swagger ? "/api/docs" : "/api/swagger"}>
        {swagger
          ? de
            ? "API-Dokumentation"
            : "API documentation"
          : "Swagger UI"}
      </Link>
      <a href="/api/openapi.json" download>
        OpenAPI JSON
      </a>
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
