// Optional teaching-only offline view with visible snapshot age and expiry.
// Saving is explicit and online; this view never confirms or changes assignments.
import { useEffect, useState, useSyncExternalStore } from "react";
import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { Loading, Notice } from "../../components/common";
import { dateTime } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import {
  clearOfflineSchedule,
  offlineScheduleRevision,
  type OfflineScheduleSnapshot,
  readOfflineSchedule,
  refreshOfflineSchedule,
  subscribeOfflineSchedule,
} from "./offline-store";
import "./subscriptions-i18n";

export function OfflineSchedule({
  actor,
  zone,
  minimal = false,
  embedded = false,
}: {
  actor: string;
  zone: string;
  minimal?: boolean;
  embedded?: boolean;
}) {
  const { t, i18n } = useTranslation("calendarSubscriptions"),
    online = useOnline();
  const { session } = useAuth();
  const version = useSyncExternalStore(
    subscribeOfflineSchedule,
    offlineScheduleRevision,
  );
  const [expiryCheck, setExpiryCheck] = useState(0);
  const [read, setRead] = useState<{
    actor: string;
    version: number;
    expiryCheck: number;
    snapshot: OfflineScheduleSnapshot | null;
  } | null>(null);
  // Effects run after render. Do not display private state from an earlier
  // account or storage generation even while the new read is still pending.
  const current =
    read?.actor === actor &&
    read.version === version &&
    read.expiryCheck === expiryCheck
      ? read
      : null;
  const snapshot = current?.snapshot;
  useEffect(() => {
    let active = true;
    void readOfflineSchedule(actor)
      .catch(() => null)
      .then((snapshot) => {
        if (active) setRead({ actor, version, expiryCheck, snapshot });
      });
    return () => {
      active = false;
    };
  }, [actor, version, expiryCheck]);
  useEffect(() => {
    if (!snapshot) return;
    const timer = window.setTimeout(
      () => setExpiryCheck((value) => value + 1),
      Math.max(0, Date.parse(snapshot.expires_at) - Date.now()),
    );
    return () => window.clearTimeout(timer);
  }, [snapshot]);
  const save = useMutation({
      mutationFn: () => refreshOfflineSchedule(actor, session),
    }),
    clear = useMutation({ mutationFn: () => clearOfflineSchedule(session) });
  const content = (
    <>
      <p>{t("offlineHelp")}</p>
      {!minimal && (
        <>
          <Button
            disabled={!online || save.isPending || clear.isPending}
            onClick={() => save.mutate()}
          >
            {t("offlineRefresh")}
          </Button>{" "}
        </>
      )}
      <Button
        variant="secondary"
        disabled={clear.isPending}
        onClick={() => {
          save.reset();
          clear.mutate();
        }}
      >
        {t("offlineClear")}
      </Button>
      <Notice>{t("offlineWarning")}</Notice>
      {!current ? (
        <Loading />
      ) : !snapshot ? (
        <p>{t("offlineEmpty")}</p>
      ) : (
        <>
          <p>
            {t("offlineAsOf")}:{" "}
            {dateTime(snapshot.saved_at, i18n.language, zone)} ·{" "}
            {t("offlineExpiry")}:{" "}
            {dateTime(snapshot.expires_at, i18n.language, zone)} · {zone}
          </p>
          {snapshot.items.length ? (
            <ul>
              {snapshot.items.map((event, index) => (
                <li key={`${event.starts_at}-${index}`}>
                  <strong>{event.title}</strong>
                  <p>
                    {dateTime(event.starts_at, i18n.language, event.time_zone)}{" "}
                    – {dateTime(event.ends_at, i18n.language, event.time_zone)}{" "}
                    · {event.time_zone}
                  </p>
                </li>
              ))}
            </ul>
          ) : (
            <p>{t("offlineNoItems")}</p>
          )}
        </>
      )}
      {snapshot && save.data?.saved_at === snapshot.saved_at && (
        <Notice>{t("offlineSaved")}</Notice>
      )}
      {(save.isError || clear.isError) && (
        <Notice kind="error">{t("offlineError")}</Notice>
      )}
    </>
  );
  if (embedded) return content;
  return (
    <details className="panel" open={minimal || undefined}>
      <summary>{t("offlineTitle")}</summary>
      {content}
    </details>
  );
}
