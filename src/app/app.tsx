/** Edition entry point, shared PWA notices and render fallback. */
import {
  Component,
  type ReactNode,
  Suspense,
  useEffect,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { useRegisterSW } from "virtual:pwa-register/react";
import EditionRoutes from "@edition-routes";
import { Loading } from "../components/common";
import { PwaInstallOffer } from "../components/pwa-install";
import { Button } from "../components/ui/button";
import { useOnline } from "../lib/online";
import { watchPwaUpdates } from "./pwa-update-check";

/** Share service-worker observation between the normal shell and its fallback. */
function usePortalUpdate() {
  const [registration, setRegistration] = useState<ServiceWorkerRegistration>();
  const {
    needRefresh: [refresh, setRefresh],
    updateServiceWorker,
  } = useRegisterSW({
    onRegisteredSW: (_, registered) => setRegistration(registered),
  });
  useEffect(() => {
    if (registration)
      return watchPwaUpdates(registration, () => setRefresh(true));
  }, [registration, setRefresh]);
  return { registration, refresh, setRefresh, updateServiceWorker };
}

/** Expose offline/update state and activate a new service worker only through the visible user action. */
function AppNotices() {
  const { t } = useTranslation();
  const online = useOnline();
  const { refresh, setRefresh, updateServiceWorker } = usePortalUpdate();
  return (
    <>
      <PwaInstallOffer enabled={online && !refresh} />
      {!online && (
        <div className="connection-banner" role="status">
          {t("offline")}
        </div>
      )}
      {refresh && (
        <div className="update-banner" role="status">
          <span>{t("updatedApp")}</span>
          <Button onClick={() => void updateServiceWorker(true)}>
            {t("update")}
          </Button>
          <Button variant="ghost" onClick={() => setRefresh(false)}>
            {t("later")}
          </Button>
        </div>
      )}
    </>
  );
}

export function App() {
  return (
    <>
      <AppNotices />
      <Suspense fallback={<Loading />}>
        <EditionRoutes />
      </Suspense>
    </>
  );
}

/** Keep route failures recoverable without exposing implementation details. */
export function RouteLoadFallback() {
  const { t } = useTranslation();
  const online = useOnline();
  const { registration, refresh, updateServiceWorker } = usePortalUpdate();
  const [updateFailed, setUpdateFailed] = useState(false);
  // The normal update banner is unmounted after a route error. A waiting
  // worker could otherwise keep serving the same old shell on every reload.
  const updateReady =
    !updateFailed &&
    (refresh || Boolean(registration?.active && registration.waiting));
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus();
  }, []);
  return (
    <main className="route-load-fallback" aria-labelledby="route-load-title">
      <section className="panel section-stack">
        <h1 ref={heading} id="route-load-title" tabIndex={-1}>
          {t("routeLoadFailed")}
        </h1>
        <p role="status">
          {t(
            !online
              ? "offline"
              : updateReady
                ? "updatedApp"
                : "routeLoadRetryHint",
          )}
        </p>
        <div className="page-actions">
          <Button
            type="button"
            disabled={!online}
            onClick={() => {
              if (!updateReady) {
                window.location.reload();
                return;
              }
              void updateServiceWorker(true).catch(() => setUpdateFailed(true));
            }}
          >
            {t(updateReady ? "update" : "retry")}
          </Button>
          <Button asChild variant="secondary">
            <a href="/">{t("routeLoadHome")}</a>
          </Button>
        </div>
      </section>
    </main>
  );
}

/** Catch render failures outside the router and offer the same recovery. */
export class ErrorBoundary extends Component<
  { children: ReactNode },
  { hasError: boolean }
> {
  state = { hasError: false };

  static getDerivedStateFromError() {
    return { hasError: true };
  }

  render() {
    return this.state.hasError ? <RouteLoadFallback /> : this.props.children;
  }
}
