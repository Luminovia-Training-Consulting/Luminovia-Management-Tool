/** Prepare and save a local ICS export for the current actor and selected civil month. */
import { useEffect, useRef, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { DateTime } from "luxon";
import { saveBlob } from "../../lib/blob-download";
import { firstLocalInstant } from "../../lib/dates";
import { db } from "../../lib/supabase";
import { requireOnline, useOnline } from "../../lib/online";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { calendarExportSchema, calendarFile } from "./ical";
import "./export-i18n";

export function CalendarExport({
  actor,
  zone,
  embedded = false,
}: {
  actor: string;
  zone: string;
  embedded?: boolean;
}) {
  const { t } = useTranslation("calendarExport");
  const online = useOnline();
  const [month, setMonth] = useState(() =>
    DateTime.now().setZone(zone).toFormat("yyyy-MM"),
  );
  const [includePrivate, setIncludePrivate] = useState(false);
  const pending = useRef<AbortController | null>(null);
  useEffect(
    () => () => {
      pending.current?.abort();
      pending.current = null;
    },
    [actor],
  );
  const exportFile = useMutation({
    mutationKey: ["calendar-export", actor],
    mutationFn: async () => {
      requireOnline();
      // Calculate civil month boundaries independently. A DST gap at the
      // first midnight can shift the start to 01:00 in the display zone.
      const firstDay = DateTime.fromFormat(month, "yyyy-MM", { zone: "UTC" });
      if (!firstDay.isValid || firstDay.toFormat("yyyy-MM") !== month)
        throw new Error("Invalid export month");
      const start = firstLocalInstant(
        firstDay.setZone(zone, { keepLocalTime: true }),
      );
      const end = firstLocalInstant(
        firstDay.plus({ months: 1 }).setZone(zone, { keepLocalTime: true }),
      );
      if (!start.isValid || !end.isValid)
        throw new Error("Invalid export time zone");
      pending.current?.abort();
      const controller = new AbortController();
      pending.current = controller;
      const { data, error } = await db()
        .rpc("export_my_calendar", {
          p_from: start.toUTC().toISO(),
          p_until: end.toUTC().toISO(),
          p_include_private: includePrivate,
        })
        .abortSignal(controller.signal);
      if (pending.current === controller) pending.current = null;
      // Auth transitions unmount this account's workspace. Even an HTTP client
      // which resolves after cancellation must not download the old account's
      // private calendar into the next account's browser session.
      if (controller.signal.aborted)
        throw new DOMException("Calendar export cancelled", "AbortError");
      if (error) throw error;
      const file = calendarFile(
        calendarExportSchema.parse(data),
        t("calendarName"),
      );
      saveBlob(
        new Blob([file], { type: "text/calendar;charset=utf-8" }),
        `luminovia-${month}.ics`,
      );
    },
  });
  const form = (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        exportFile.mutate();
      }}
    >
      <p>{t("help")}</p>
      <Field id="calendar-export-month" label={t("month")}>
        <input
          id="calendar-export-month"
          type="month"
          value={month}
          disabled={exportFile.isPending}
          onChange={(event) => {
            setMonth(event.target.value);
            exportFile.reset();
          }}
        />
      </Field>
      <label className="notification-preference">
        <input
          type="checkbox"
          checked={includePrivate}
          disabled={exportFile.isPending}
          onChange={(event) => {
            setIncludePrivate(event.target.checked);
            exportFile.reset();
          }}
        />
        <span>{t("private")}</span>
      </label>
      <p>{t("privacy")}</p>
      {exportFile.isError &&
        !(
          exportFile.error instanceof DOMException &&
          exportFile.error.name === "AbortError"
        ) && <Notice kind="error">{t("error")}</Notice>}
      {exportFile.isSuccess && <Notice>{t("downloaded")}</Notice>}
      <Button
        type="submit"
        disabled={!online || exportFile.isPending || !month}
      >
        {t("download")}
      </Button>
    </form>
  );
  if (embedded) return form;
  return (
    <details className="panel">
      <summary>{t("title")}</summary>
      {form}
    </details>
  );
}
