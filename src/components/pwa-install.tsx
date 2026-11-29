import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { isAppleMobile, isStandaloneWebApp } from "../lib/pwa-platform";
import { Button } from "./ui/button";

type InstallPrompt = Event & { prompt: () => Promise<unknown> };

/** Offer the native install prompt or the Apple home-screen instructions. */
export function PwaInstallOffer({ enabled }: { enabled: boolean }) {
  const { t } = useTranslation();
  const request = useRef<InstallPrompt>(null);
  const [available, setAvailable] = useState(false);
  const [showAppleGuide, setShowAppleGuide] = useState(
    () => isAppleMobile() && !isStandaloneWebApp(),
  );
  useEffect(() => {
    const ready = (event: Event) => {
      if (!("prompt" in event) || typeof event.prompt !== "function") return;
      event.preventDefault();
      request.current = event as InstallPrompt;
      setAvailable(true);
    };
    const installed = () => {
      request.current = null;
      setAvailable(false);
      setShowAppleGuide(false);
    };
    window.addEventListener("beforeinstallprompt", ready);
    window.addEventListener("appinstalled", installed);
    return () => {
      window.removeEventListener("beforeinstallprompt", ready);
      window.removeEventListener("appinstalled", installed);
    };
  }, []);

  if (!enabled || (!available && !showAppleGuide)) return null;
  function clear() {
    request.current = null;
    setAvailable(false);
    setShowAppleGuide(false);
  }
  function install() {
    const prompt = request.current;
    clear();
    if (prompt) void prompt.prompt().catch(() => undefined);
  }

  return (
    <div
      className="pwa-install-offer"
      role="group"
      aria-label={t("appInstallation")}
    >
      {available ? (
        <Button variant="secondary" onClick={install}>
          {t("installApp")}
        </Button>
      ) : (
        <details className="pwa-install-guide">
          <summary>{t("appleInstallGuide")}</summary>
          <p>{t("appleInstallInstructions")}</p>
        </details>
      )}
      <Button variant="ghost" onClick={clear}>
        {t("later")}
      </Button>
    </div>
  );
}
