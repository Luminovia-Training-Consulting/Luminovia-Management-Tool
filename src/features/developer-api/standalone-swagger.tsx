/** Render the complete edition-specific specification without enabling requests. */
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { ApiDownloads, ApiNavigation } from "./api-navigation";
import { ApiCatalogue, type ApiDocument } from "./api-catalogue";
import { Preferences } from "../../components/preferences";
import { PageHeading } from "../../components/common";
import { Button } from "../../components/ui/button";
import { portalInternalEdition } from "../../lib/installation-brand";
import "./explorer.css";

const openApiUrl = "/api/openapi.json";
const readOnly = [] as const;

async function loadSpecification(signal: AbortSignal): Promise<ApiDocument> {
  const response = await fetch(openApiUrl, { signal, credentials: "omit" });
  if (!response.ok) throw new Error("OpenAPI document unavailable");
  const spec = await response.json();
  if (
    typeof spec?.openapi !== "string" ||
    !spec.paths ||
    typeof spec.paths !== "object"
  )
    throw new Error("Invalid OpenAPI document");
  return spec;
}

export function StandaloneSwagger() {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  const spec = useQuery({
    queryKey: ["standalone-openapi"],
    queryFn: ({ signal }) => loadSpecification(signal),
    gcTime: 0,
    retry: false,
  });

  return (
    <div className="standalone-swagger">
      <div className="standalone-swagger-content">
        <PageHeading
          eyebrow={de ? "Referenz · Nur lesen" : "Reference · read-only"}
          title="Swagger UI"
          tone="violet"
          description={
            de
              ? "Sieh Parameter und Antworten nach. Öffne die API-Dokumentation, um Anfragen mit deinem Konto zu testen."
              : "Look up parameters and responses. Open the API documentation to try requests with your account."
          }
          action={<Preferences />}
        />
        <ApiNavigation />
        <div className="api-doc-actions">
          {!portalInternalEdition && <ApiDownloads />}
          <Button asChild variant="secondary">
            <Link to="/">{de ? "Zum Portal" : "Back to portal"}</Link>
          </Button>
        </div>
        {spec.isPending && (
          <p role="status">
            {de
              ? "API-Dokumentation wird geladen …"
              : "Loading API documentation …"}
          </p>
        )}
        {spec.isError && (
          <>
            <p role="alert">
              {de
                ? "Die OpenAPI-Datei konnte nicht geladen werden."
                : "The OpenAPI document could not be loaded."}
            </p>
            <Button variant="secondary" onClick={() => void spec.refetch()}>
              {de ? "Erneut versuchen" : "Try again"}
            </Button>
          </>
        )}
        {spec.data && (
          <ApiCatalogue
            document={spec.data}
            supportedSubmitMethods={readOnly}
            requestInterceptor={async () => {
              throw new Error("api_requests_disabled");
            }}
          />
        )}
      </div>
    </div>
  );
}
