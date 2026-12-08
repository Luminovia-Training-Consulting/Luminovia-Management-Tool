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

  const [activation, setActivation] = useState<"working" | "failed">();
  const activationTimeout = useRef<number | null>(null);
  useEffect(() => {
    return () => {
      if (activationTimeout.current !== null) {
        window.clearTimeout(activationTimeout.current);
        activationTimeout.current = null;
      }
    };
  }, []);

  /**
   * Workbox requests activation and reloads when the new worker takes control.
   * Sending the request does not confirm the browser actually switched workers.
   */
  function activate() {
    if (activationTimeout.current !== null || !navigator.onLine) return;
    setActivation("working");
    function fail() {
      if (activationTimeout.current !== timer) return;
      window.clearTimeout(timer);
      activationTimeout.current = null;
      setActivation("failed");
    }
    const timer = window.setTimeout(fail, 12_000);
    activationTimeout.current = timer;
    void updateServiceWorker(true).catch(fail);
  }

  return { registration, refresh, setRefresh, activation, activate };
}

/** Expose offline/update state and activate a new service worker only through the visible user action. */
function AppNotices() {
  const { t } = useTranslation();
  const online = useOnline();
  const { refresh, setRefresh, activation, activate } = usePortalUpdate();
  const activating = activation === "working";
  return (
    <>
      <PwaInstallOffer enabled={online && !refresh} />
      {!online && (
        <div className="connection-banner" role="status">
          {t("offline")}
        </div>
      )}
      {refresh && (
        <div className="update-banner">
          <span role="status">
            {t(
              activating
                ? "updatingApp"
                : activation === "failed"
                  ? "updateAppFailed"
                  : "updatedApp",
            )}
          </span>
          <div className="update-banner-actions">
            <Button disabled={!online || activating} onClick={activate}>
              {t(activation === "failed" ? "retry" : "update")}
            </Button>
            <Button
              variant="ghost"
              disabled={activating}
              onClick={() => setRefresh(false)}
            >
              {t("later")}
            </Button>
          </div>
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
  const { registration, refresh, activation, activate } = usePortalUpdate();
  const activating = activation === "working";
  // A waiting worker can otherwise serve the same old shell on every reload.
  const updateReady =
    activation !== "failed" &&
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
              : activating
                ? "updatingApp"
                : activation === "failed"
                  ? "updateAppFailed"
                  : updateReady
                    ? "updatedApp"
                    : "routeLoadRetryHint",
          )}
        </p>
        <div className="page-actions">
          <Button
            type="button"
            disabled={!online || activating}
            onClick={() => {
              if (updateReady) activate();
              else window.location.reload();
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
