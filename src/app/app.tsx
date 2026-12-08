/** Edition entry point, shared PWA notices and render fallback. */
import {
  Component,
  createContext,
  type ReactNode,
  Suspense,
  useCallback,
  useContext,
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

function usePortalUpdateState() {
  const [registration, setRegistration] = useState<ServiceWorkerRegistration>();
  const [activatedElsewhere, setActivatedElsewhere] = useState(false);
  const [offerReload, setOfferReload] = useState(false);
  const [activation, setActivation] = useState<"working" | "failed">();
  const activationTimeout = useRef<number | null>(null);
  const reloading = useRef(false);

  const onNewController = useCallback(() => {
    if (reloading.current) return;
    if (activationTimeout.current !== null) {
      window.clearTimeout(activationTimeout.current);
      activationTimeout.current = null;
      reloading.current = true;
      window.location.reload();
      return;
    }
    setActivation(undefined);
    setActivatedElsewhere(true);
    setOfferReload(true);
  }, []);

  const {
    needRefresh: [waiting, setWaiting],
    updateServiceWorker,
  } = useRegisterSW({
    onRegisteredSW: (_, registered) => setRegistration(registered),
    onNeedReload: onNewController,
  });
  useEffect(() => {
    if (registration)
      return watchPwaUpdates(registration, () => setWaiting(true));
  }, [registration, setWaiting]);

  useEffect(() => {
    const workers = navigator.serviceWorker;
    let previous = workers?.controller;
    function controllerChanged() {
      const current = workers.controller;
      if (current && previous && current !== previous) onNewController();
      previous = current;
    }
    workers?.addEventListener("controllerchange", controllerChanged);
    return () => {
      workers?.removeEventListener("controllerchange", controllerChanged);
      if (activationTimeout.current !== null) {
        window.clearTimeout(activationTimeout.current);
        activationTimeout.current = null;
      }
    };
  }, [onNewController]);

  /**
   * Reload only this tab after its explicit request. Another tab may already
   * have activated the worker while this tab was editing a form.
   */
  function activate() {
    if (
      activationTimeout.current !== null ||
      reloading.current ||
      !navigator.onLine
    )
      return;
    if (activatedElsewhere && !registration?.waiting) {
      reloading.current = true;
      window.location.reload();
      return;
    }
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

  function dismiss() {
    setWaiting(false);
    setOfferReload(false);
  }
  return {
    registration,
    refresh: waiting || offerReload,
    activatedElsewhere,
    activation,
    activate,
    dismiss,
  };
}

const PortalUpdateContext = createContext<ReturnType<
  typeof usePortalUpdateState
> | null>(null);

/** Keep one registration alive across route changes and render recovery. */
export function PortalUpdateProvider({ children }: { children: ReactNode }) {
  const update = usePortalUpdateState();
  return (
    <PortalUpdateContext.Provider value={update}>
      {children}
    </PortalUpdateContext.Provider>
  );
}

function usePortalUpdate() {
  const update = useContext(PortalUpdateContext);
  if (!update) throw new Error("PortalUpdateProvider is required");
  return update;
}

/** Expose offline/update state and activate a new service worker only through the visible user action. */
function AppNotices() {
  const { t } = useTranslation();
  const online = useOnline();
  const {
    refresh,
    activation,
    activate,
    dismiss,
    activatedElsewhere,
    registration,
  } = usePortalUpdate();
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
                  : activatedElsewhere && !registration?.waiting
                    ? "updateReadyToReload"
                    : "updatedApp",
            )}
          </span>
          <div className="update-banner-actions">
            <Button disabled={!online || activating} onClick={activate}>
              {t(activation === "failed" ? "retry" : "update")}
            </Button>
            <Button variant="ghost" disabled={activating} onClick={dismiss}>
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
  const { registration, refresh, activation, activate, activatedElsewhere } =
    usePortalUpdate();
  const activating = activation === "working";
  // A waiting worker can otherwise serve the same old shell on every reload.
  const updateReady =
    activation !== "failed" &&
    (refresh ||
      activatedElsewhere ||
      Boolean(registration?.active && registration.waiting));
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
