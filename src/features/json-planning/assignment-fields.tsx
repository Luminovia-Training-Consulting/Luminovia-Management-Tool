/** Direct staff form keeps accepted slots exact and submits only the fields changed. */
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { DateTime } from "luxon";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import {
  money as formatMoney,
  validScheduleIntervals,
  zonedInstantForScheduleEdit,
} from "../../lib/dates";
import { currencyCodes } from "../../lib/currencies";
import { localSessionTime } from "../jobs/session-schedule";
import {
  editableJobValues,
  jobPatchSchema,
  type JsonJobSnapshot,
} from "./contracts";

type SessionRow = {
  key: string;
  start: string;
  end: string;
  originalStart?: string;
  originalEnd?: string;
};
type FormProps = {
  snapshot: JsonJobSnapshot;
  disabled: boolean;
  onApply: (
    changes: Record<
      string,
      string | number | { starts_at: string; ends_at: string }[]
    >,
    reason?: string,
  ) => void;
};
const money = [
  "amount",
  "total_amount",
  "gross_amount",
  "gross_total_amount",
] as const;
const rates = [
  "per_hour",
  "per_teaching_unit",
  "per_day",
  "fixed_total",
] as const;
const textFields = ["title", "description", "terms"] as const;

/** Keep earlier slots visible, read-only and unmodified by future schedule edits. */
export function AssignmentEditFields({
  snapshot,
  disabled,
  onApply,
}: FormProps) {
  const { t, i18n } = useTranslation("jsonPlanning");
  const prefix = useId();
  const fields = editableJobValues(snapshot);
  // Confirmed orders retain their reviewed time zone in the read-only snapshot.
  const zone =
    jobPatchSchema.shape.time_zone.safeParse(snapshot.fields.time_zone).data ??
    "UTC";
  const compensationCap = snapshot.compensation_cap;
  const confirmedFlatRate =
    Boolean(snapshot.assignment_id) &&
    fields.rate_unit === "fixed_total" &&
    "total_amount" in fields;
  const original = jobPatchSchema.shape.sessions.safeParse(fields.sessions);
  const existing = original.success ? (original.data ?? []) : [];
  const [values, setValues] = useState<Record<string, string>>({});
  const [openedAt] = useState(Date.now);
  const [reason, setReason] = useState("");
  const [badSchedule, setBadSchedule] = useState(false);
  const [rows, setRows] = useState<SessionRow[]>(() =>
    existing.map((slot, index) => ({
      key: String(index),
      start: localSessionTime(slot.starts_at, zone),
      end: localSessionTime(slot.ends_at, zone),
      originalStart: slot.starts_at,
      originalEnd: slot.ends_at,
    })),
  );
  const update = (key: string, value: string) =>
    setValues((draft) => ({ ...draft, [key]: value }));
  const changeRow = (key: string, field: "start" | "end", value: string) => {
    setRows((current) =>
      current.map((slot) =>
        slot.key === key ? { ...slot, [field]: value } : slot,
      ),
    );
    setBadSchedule(false);
  };
  const display = (name: string) => values[name] ?? String(fields[name] ?? "");
  return (
    <form
      className="json-planning"
      onSubmit={(event) => {
        event.preventDefault();
        event.stopPropagation();
        const changed: Parameters<FormProps["onApply"]>[0] = {};
        for (const [key, value] of Object.entries(values)) {
          const next = money.some((name) => name === key)
            ? Number(value)
            : value;
          if (next !== fields[key]) changed[key] = next;
        }
        if (original.success && original.data) {
          const sessions = rows.map((row) => ({
            starts_at: zonedInstantForScheduleEdit(
              row.start,
              zone,
              row.originalStart,
              zone,
            ),
            ends_at: zonedInstantForScheduleEdit(
              row.end,
              zone,
              row.originalEnd,
              zone,
            ),
          }));
          if (!sessions.length || !validScheduleIntervals(sessions)) {
            setBadSchedule(true);
            return;
          }
          const checked = jobPatchSchema.shape.sessions.parse(sessions)!;
          if (JSON.stringify(checked) !== JSON.stringify(existing))
            changed.sessions = checked;
        }
        if (Object.keys(changed).length) onApply(changed, reason);
      }}
    >
      <div className="json-planning-fields">
        {money
          .filter(
            (name) =>
              name in fields && !(confirmedFlatRate && name === "amount"),
          )
          .map((name) => (
            <Field key={name} id={`${prefix}-${name}`} label={t(name)}>
              <input
                type="number"
                step="0.01"
                min="0"
                required
                value={display(name)}
                disabled={disabled}
                onChange={(event) => update(name, event.target.value)}
              />
            </Field>
          ))}
        {"currency" in fields && (
          <Field id={`${prefix}-currency`} label={t("currency")}>
            <select
              value={display("currency")}
              disabled={disabled || Boolean(snapshot.assignment_id)}
              onChange={(event) => update("currency", event.target.value)}
            >
              {currencyCodes.map((code) => (
                <option key={code}>{code}</option>
              ))}
            </select>
          </Field>
        )}
        {"rate_unit" in fields && (
          <Field id={`${prefix}-rate`} label={t("rate")}>
            <select
              value={display("rate_unit")}
              disabled={disabled || Boolean(snapshot.assignment_id)}
              onChange={(event) => update("rate_unit", event.target.value)}
            >
              {rates.map((rate) => (
                <option key={rate} value={rate}>
                  {t(rate)}
                </option>
              ))}
            </select>
          </Field>
        )}
      </div>
      {compensationCap && (
        <p className="muted">
          {t("acceptedBudgetLimit", {
            amount: formatMoney(
              compensationCap.amount,
              compensationCap.currency,
              i18n.language,
            ),
            total: formatMoney(
              compensationCap.total_amount,
              compensationCap.currency,
              i18n.language,
            ),
          })}
        </p>
      )}
      {original.success && original.data && (
        <fieldset className="json-planning-sessions">
          <legend>
            {t("sessions")} · {zone}
          </legend>
          <p className="muted">{t("availabilityHelp")}</p>
          {rows.map((row, index) => {
            const past =
              row.originalStart !== undefined &&
              DateTime.fromISO(row.originalStart).toMillis() <= openedAt;
            return (
              <div key={row.key} className="json-planning-fields">
                <Field
                  id={`${prefix}-start-${row.key}`}
                  label={`${t("startsLocal")} ${index + 1}`}
                >
                  <input
                    type="datetime-local"
                    value={row.start}
                    lang={i18n.language}
                    required
                    disabled={disabled || past}
                    onChange={(event) =>
                      changeRow(row.key, "start", event.target.value)
                    }
                  />
                </Field>
                <Field
                  id={`${prefix}-end-${row.key}`}
                  label={`${t("endsLocal")} ${index + 1}`}
                >
                  <input
                    type="datetime-local"
                    value={row.end}
                    lang={i18n.language}
                    required
                    disabled={disabled || past}
                    onChange={(event) =>
                      changeRow(row.key, "end", event.target.value)
                    }
                  />
                </Field>
                <Button
                  type="button"
                  variant="ghost"
                  disabled={disabled || past || rows.length < 2}
                  onClick={() =>
                    setRows((current) =>
                      current.filter(({ key }) => key !== row.key),
                    )
                  }
                >
                  {t("remove")}
                </Button>
              </div>
            );
          })}
          <Button
            type="button"
            variant="secondary"
            disabled={disabled || rows.length === 60}
            onClick={() =>
              setRows((current) => [
                ...current,
                { key: crypto.randomUUID(), start: "", end: "" },
              ])
            }
          >
            {t("add")}
          </Button>
          {badSchedule && <Notice kind="error">{t("scheduleInvalid")}</Notice>}
        </fieldset>
      )}
      {textFields
        .filter((name) => name in fields)
        .map((name) => (
          <Field key={name} id={`${prefix}-${name}`} label={t(name)}>
            {name === "title" ? (
              <input
                required
                value={display(name)}
                maxLength={200}
                disabled={disabled}
                onChange={(event) => update(name, event.target.value)}
              />
            ) : (
              <textarea
                rows={name === "terms" ? 4 : 3}
                value={display(name)}
                maxLength={12000}
                disabled={disabled}
                onChange={(event) => update(name, event.target.value)}
              />
            )}
          </Field>
        ))}
      <Field id={`${prefix}-reason`} label={t("reason")}>
        <input
          value={reason}
          onChange={(event) => setReason(event.target.value)}
          maxLength={2000}
          disabled={disabled}
        />
      </Field>
      <div className="json-planning-actions">
        <Button type="submit" disabled={disabled}>
          {t("apply")}
        </Button>
      </div>
    </form>
  );
}
