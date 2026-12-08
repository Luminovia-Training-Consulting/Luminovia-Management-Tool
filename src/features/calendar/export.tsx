/** Prepare and save a local ICS export for the current actor and selected civil dates. */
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
  const [range, setRange] = useState<{ from: string; through: string } | null>(
    null,
  );
  const monthStart = DateTime.fromFormat(month, "yyyy-MM", { zone: "UTC" });
  const firstDay = monthStart.toISODate() ?? "";
  const lastDay = monthStart.endOf("month").toISODate() ?? "";
  const validRange =
    !range ||
    (range.from >= firstDay &&
      range.through <= lastDay &&
      range.from <= range.through);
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
      if (!firstDay || monthStart.toFormat("yyyy-MM") !== month || !validRange)
        throw new Error("Invalid export dates");
      const from = range
        ? DateTime.fromISO(range.from, { zone: "UTC" })
        : monthStart;
      const until = range
        ? DateTime.fromISO(range.through, { zone: "UTC" }).plus({ days: 1 })
        : monthStart.plus({ months: 1 });
      // Resolve both local day boundaries independently through DST changes.
      const start = firstLocalInstant(
        from.setZone(zone, { keepLocalTime: true }),
      );
      const end = firstLocalInstant(
        until.setZone(zone, { keepLocalTime: true }),
      );
      if (!start.isValid || !end.isValid || start >= end)
        throw new Error("Invalid export time range");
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
        `luminovia-${range ? `${range.from}_${range.through}` : month}.ics`,
      );
    },
  });
  const form = (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        if (firstDay && validRange) exportFile.mutate();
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
            setRange(null);
            exportFile.reset();
          }}
        />
      </Field>
      <label className="notification-preference">
        <input
          type="checkbox"
          checked={range !== null}
          disabled={!firstDay || exportFile.isPending}
          onChange={(event) => {
            setRange(
              event.target.checked
                ? { from: firstDay, through: lastDay }
                : null,
            );
            exportFile.reset();
          }}
        />
        <span>{t("limitDates")}</span>
      </label>
      {range && (
        <>
          <Field id="calendar-export-from" label={t("from")}>
            <input
              id="calendar-export-from"
              type="date"
              min={firstDay}
              max={lastDay}
              value={range.from}
              disabled={exportFile.isPending}
              onChange={(event) => {
                setRange({ ...range, from: event.target.value });
                exportFile.reset();
              }}
            />
          </Field>
          <Field
            id="calendar-export-through"
            label={t("through")}
            error={!validRange && t("invalidRange")}
          >
            <input
              id="calendar-export-through"
              type="date"
              min={firstDay}
              max={lastDay}
              value={range.through}
              disabled={exportFile.isPending}
              onChange={(event) => {
                setRange({ ...range, through: event.target.value });
                exportFile.reset();
              }}
            />
          </Field>
        </>
      )}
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
        ) && (
          <Notice kind="error">
            {t(
              typeof exportFile.error === "object" &&
                exportFile.error !== null &&
                "code" in exportFile.error &&
                exportFile.error.code === "54000"
                ? "tooManyEvents"
                : "error",
            )}
          </Notice>
        )}
      {exportFile.isSuccess && <Notice>{t("downloaded")}</Notice>}
      <Button
        type="submit"
        disabled={!online || exportFile.isPending || !firstDay || !validRange}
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
