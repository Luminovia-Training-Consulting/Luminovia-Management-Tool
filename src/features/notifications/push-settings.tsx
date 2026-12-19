// Explicit per-device consent and removal use server confirmation; browser
// cleanup is fenced to the actor that initiated the asynchronous operation.
import { useEffect, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { requireOnline, useOnline } from "../../lib/online";
import {
  bindPushDevice,
  browserSubscription,
  clearPushDevice,
  currentPushToken,
  pushCapability,
  pushSupported,
} from "./push-browser";
import {
  pushDevicesQuery,
  pushKey,
  registerPushDevice,
  removePushDevice,
} from "./push-api";
import { dateTime } from "../../lib/dates";
import i18n from "../../lib/i18n";

const de = {
  title: "Push auf deinen Geräten",
  help: "Aktiviere Push auf jedem Gerät, auf dem du Hinweise erhalten möchtest. Der Browser fragt nach deiner Freigabe. Auf dem Sperrbildschirm erscheint nur ein allgemeiner Portal-Hinweis. Die Zustell-Ruhezeiten gelten auch für Push.",
  unsupported:
    "Dieser Browser unterstützt Push hier nicht. Auf iPhone und iPad ist dafür eine unterstützte, zum Home-Bildschirm hinzugefügte Web-App erforderlich.",
  unavailable:
    "Push ist auf diesem Server noch nicht für den Versand eingerichtet.",
  enable: "Push auf diesem Gerät aktivieren",
  enabled: "Dieses Gerät ist verbunden.",
  renew: "Push auf diesem Gerät verlängern",
  expiry: "Aktiv bis {{date}}",
  expiresSoon:
    "Die Freigabe für dieses Gerät läuft bald ab. Verlängere sie hier, wenn du weiter Push erhalten möchtest.",
  remove: "Gerät entfernen",
  current: "Dieses Gerät",
  deviceLabel: "Gerätename (optional)",
  deviceLabelHint:
    "Zum Beispiel Arbeits-Laptop oder Privathandy (max. 80 Zeichen).",
  error:
    "Push konnte nicht geändert werden. Prüfe Browserberechtigung, installierte Web-App und Verbindung.",
  saved: "Push-Einstellung bestätigt.",
  removalCleanupFailed:
    "Das Gerät wurde auf dem Server entfernt. Die lokale Push-Verknüpfung im Browser konnte nicht vollständig entfernt werden.",
  devices: "Deine verbundenen Geräte",
  install:
    "Auf iPhone und iPad: Öffne die Seite in einem unterstützten Browser, wähle Teilen → Zum Home-Bildschirm und öffne anschließend die installierte Web-App. Web Push benötigt iOS/iPadOS16.4 oder neuer.",
  blocked:
    "Benachrichtigungen sind im Browser gesperrt. Erlaube sie in den Website-Einstellungen und prüfe die Benachrichtigungseinstellungen deines Betriebssystems. Lade diese Seite danach neu.",
  installHelp:
    "Desktop: Installiere Luminovia über das Installationssymbol oder Browsermenü. Android: Wähle App installieren oder Zum Startbildschirm hinzufügen. Push bleibt von Browser, Geräteberechtigung und Betriebssystem abhängig.",
};
const en: Record<keyof typeof de, string> = {
  title: "Push on your devices",
  help: "Enable push on each device where you want alerts. Your browser asks for permission. The lock screen shows only a generic portal update. Delivery quiet hours also apply to push.",
  unsupported:
    "This browser does not support push here. iPhone and iPad require a supported web app added to the Home Screen.",
  unavailable: "Push delivery has not been configured on this server yet.",
  enable: "Enable push on this device",
  enabled: "This device is connected.",
  renew: "Renew push on this device",
  expiry: "Active until {{date}}",
  expiresSoon:
    "Consent for this device expires soon. Renew it here to keep receiving push alerts.",
  remove: "Remove device",
  current: "This device",
  deviceLabel: "Device name (optional)",
  deviceLabelHint:
    "For example Work laptop or Personal phone (max. 80 characters).",
  error:
    "Push could not be changed. Check browser permission, installed web app and connection.",
  saved: "Push setting confirmed.",
  removalCleanupFailed:
    "The device was removed from the server. The browser's local push binding could not be fully removed.",
  devices: "Your connected devices",
  install:
    "On iPhone and iPad: open this page in a supported browser, choose Share → Add to Home Screen, then open the installed web app. Web Push requires iOS/iPadOS16.4 or newer.",
  blocked:
    "Notifications are blocked in your browser. Allow them in the site settings and check your operating system notification settings. Reload this page afterwards.",
  installHelp:
    "Desktop: install Luminovia using the install icon or browser menu. Android: choose Install app or Add to Home screen. Push depends on browser support, device permission and operating system settings.",
};
i18n.addResourceBundle("de", "push", de);
i18n.addResourceBundle("en", "push", en);

export function PushSettings({ actor }: { actor: string }) {
  const { t, i18n: locale } = useTranslation("push");
  const client = useQueryClient();
  const online = useOnline();
  const capability = pushCapability();
  const query = useQuery(pushDevicesQuery(actor));
  const [token, setToken] = useState<string | null>(null);
  const [label, setLabel] = useState("");
  const [tokenError, setTokenError] = useState(false);
  const [removalCleanupFailed, setRemovalCleanupFailed] = useState(false);
  const [openedAt] = useState(Date.now);
  const currentDevice = query.data?.devices.find(
    (device) => device.device_token === token,
  );
  const expiresSoon =
    currentDevice !== undefined &&
    Date.parse(currentDevice.expires_at) <=
      Math.max(openedAt, query.dataUpdatedAt) + 7 * 86400_000;

  const liveActor = useRef<string | null>(actor);
  useEffect(() => {
    liveActor.current = actor;
    return () => {
      liveActor.current = null;
    };
  }, [actor]);
  useEffect(() => {
    let active = true;
    if (pushSupported()) {
      void currentPushToken(actor)
        .then((value) => {
          if (active) {
            setTokenError(false);
            setToken(value);
          }
        })
        .catch(() => {
          if (active) setTokenError(true);
        });
    }
    return () => {
      active = false;
    };
  }, [actor]);
  const enable = useMutation({
    mutationFn: async () => {
      requireOnline();
      const key = query.data?.public_key;
      if (!query.data?.enabled || !key) throw new Error("push_unavailable");
      const subscription = await browserSubscription(key);
      // Keep the existing device binding usable while an explicit renewal is in flight.
      const deviceToken = currentDevice?.device_token ?? crypto.randomUUID();
      if (liveActor.current !== actor) {
        await subscription.unsubscribe();
        throw new Error("push_actor_changed");
      }
      try {
        await registerPushDevice(
          subscription.toJSON(),
          deviceToken,
          label.trim() || t("current"),
          key,
        );
        if (liveActor.current !== actor) throw new Error("push_actor_changed");
        await bindPushDevice(actor, deviceToken);
        if (liveActor.current !== actor) throw new Error("push_actor_changed");
        setToken(deviceToken);
      } catch (error) {
        if (!currentDevice || liveActor.current !== actor)
          await subscription.unsubscribe();
        throw error;
      }
    },
    onSuccess: () => {
      if (liveActor.current === actor) {
        setRemovalCleanupFailed(false);
        setLabel("");
      }
    },
    // A VAPID rotation or an expired consent can invalidate a cached key.
    // Refresh before the next explicit registration, never auto-subscribe.
    onSettled: () => client.invalidateQueries({ queryKey: pushKey(actor) }),
  });
  const remove = useMutation({
    mutationFn: async ({ id }: { id: string; current: boolean }) => {
      requireOnline();
      const removed = await removePushDevice(id);
      if (!removed) throw new Error("push_device_changed");
    },
    onMutate: () => setRemovalCleanupFailed(false),
    onSuccess: async (_, { id, current }) => {
      const { queryKey } = pushDevicesQuery(actor);
      // The device is already gone on the server, even if browser cleanup fails.
      client.setQueryData(
        queryKey,
        (previous) =>
          previous && {
            ...previous,
            devices: previous.devices.filter((device) => device.id !== id),
          },
      );
      const refresh = client.invalidateQueries({ queryKey });
      if (current && liveActor.current === actor) {
        try {
          await clearPushDevice(actor);
          if (liveActor.current === actor) setToken(null);
        } catch {
          if (liveActor.current === actor) setRemovalCleanupFailed(true);
        }
      }
      await refresh;
    },
  });
  return (
    <section className="panel notification-preferences">
      <h2>{t("title")}</h2>
      <p>{t("help")}</p>
      <p>{t("installHelp")}</p>
      {capability !== "ready" && <p>{t(capability)}</p>}
      {query.isPending ? (
        <Loading />
      ) : query.isError ? (
        <ErrorState retry={() => void query.refetch()} />
      ) : (
        <>
          {!query.data.enabled ? (
            <p>{t("unavailable")}</p>
          ) : capability === "ready" ? (
            <>
              {expiresSoon && <p>{t("expiresSoon")}</p>}
              {(!currentDevice || expiresSoon) && (
                <Field
                  id={`push-device-label-${actor}`}
                  label={t("deviceLabel")}
                  hint={t("deviceLabelHint")}
                >
                  <input
                    id={`push-device-label-${actor}`}
                    maxLength={80}
                    placeholder={t("current")}
                    disabled={!online || enable.isPending || remove.isPending}
                    value={label}
                    onChange={(event) => setLabel(event.target.value)}
                  />
                </Field>
              )}
              <Button
                disabled={
                  !online ||
                  enable.isPending ||
                  remove.isPending ||
                  Boolean(currentDevice && !expiresSoon)
                }
                onClick={() => enable.mutate()}
              >
                {t(expiresSoon ? "renew" : "enable")}
              </Button>
            </>
          ) : null}
          {query.data.devices.length > 0 && (
            <>
              <h3>{t("devices")}</h3>
              <ul>
                {query.data.devices.map((device) => (
                  <li key={device.id}>
                    <span>
                      {device.label}
                      {device.device_token === token
                        ? ` · ${t("enabled")}`
                        : ""}
                    </span>{" "}
                    <small className="muted">
                      {t("expiry", {
                        date: dateTime(
                          device.expires_at,
                          locale.language,
                          Intl.DateTimeFormat().resolvedOptions().timeZone,
                        ),
                      })}
                    </small>{" "}
                    <Button
                      variant="ghost"
                      disabled={!online || remove.isPending || enable.isPending}
                      onClick={() =>
                        remove.mutate({
                          id: device.id,
                          current: device.device_token === token,
                        })
                      }
                    >
                      {t("remove")}
                    </Button>
                  </li>
                ))}
              </ul>
            </>
          )}
        </>
      )}
      {(enable.isError || remove.isError || tokenError) && (
        <Notice kind="error">{t("error")}</Notice>
      )}
      {removalCleanupFailed && (
        <Notice kind="error">{t("removalCleanupFailed")}</Notice>
      )}
      {!removalCleanupFailed && (enable.isSuccess || remove.isSuccess) && (
        <Notice>{t("saved")}</Notice>
      )}
    </section>
  );
}
