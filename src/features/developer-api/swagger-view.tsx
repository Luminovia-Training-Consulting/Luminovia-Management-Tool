import { useEffect, useEffectEvent, useRef } from "react";
import SwaggerUI from "swagger-ui-dist/swagger-ui-bundle.js";
import "swagger-ui-dist/swagger-ui.css";
import type { ExplorerRequest } from "./request-boundary";

type SwaggerViewProps = {
  spec: object;
  supportedSubmitMethods: readonly string[];
  requestInterceptor: (request: ExplorerRequest) => Promise<ExplorerRequest>;
};

/** Mount the standalone Swagger renderer in its own DOM subtree. */
export function SwaggerView({
  spec,
  supportedSubmitMethods,
  requestInterceptor,
}: SwaggerViewProps) {
  const container = useRef<HTMLDivElement>(null);
  const instance = useRef<ReturnType<typeof SwaggerUI> | null>(null);
  const intercept = useEffectEvent(requestInterceptor);

  useEffect(() => {
    const host = container.current;
    if (!host) return;
    const lifetime = new AbortController();
    const subscribe = (onClose: () => void) => {
      lifetime.signal.addEventListener("abort", onClose);
      return () => lifetime.signal.removeEventListener("abort", onClose);
    };
    const active = () => !lifetime.signal.aborted;
    const target = document.createElement("div");
    host.append(target);
    // Swagger places its server title outside an otherwise empty label.
    // Switching catalogue pages can mount a new selector after the initial render.
    const labels = new MutationObserver(() => {
      for (const select of target.querySelectorAll(
        ".servers select:not([aria-label], [aria-labelledby])",
      )) {
        select.setAttribute("aria-label", "API Server");
      }
    });
    labels.observe(target, { childList: true, subtree: true });
    instance.current = SwaggerUI({
      domNode: target,
      docExpansion: "list",
      defaultModelsExpandDepth: 0,
      plugins: [
        () => ({
          wrapComponents: {
            App: (App, { React }) =>
              function MountedSwagger(props) {
                return React.useSyncExternalStore(subscribe, active)
                  ? React.createElement(App, props)
                  : null;
              },
          },
        }),
      ],
      validatorUrl: null,
      queryConfigEnabled: false,
      requestSnippetsEnabled: false,
      showMutatedRequest: false,
      persistAuthorization: false,
      supportedSubmitMethods,
      requestInterceptor: async (request) => {
        if (!active()) throw new Error("api_view_closed");
        const allowed = await intercept(request);
        if (!active()) throw new Error("api_view_closed");
        return allowed;
      },
    });
    return () => {
      instance.current = null;
      labels.disconnect();
      lifetime.abort();
      target.remove();
    };
  }, [supportedSubmitMethods]);

  useEffect(() => {
    instance.current?.specActions.updateLoadingStatus("success");
    // Swagger needs the source text for its layout and reference diagnostics.
    // The catalogue passes one bounded page so this parser never gets the full document.
    instance.current?.specActions.updateSpec(JSON.stringify(spec));
  }, [spec, supportedSubmitMethods]);

  return <div ref={container} />;
}
