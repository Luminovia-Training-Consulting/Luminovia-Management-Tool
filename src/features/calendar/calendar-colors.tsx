/** Read and save each actor's private calendar event colors using a versioned RPC. */
import { useState } from "react";
import { calendarColorsQuery, type CalendarColors } from "./calendar-color-api";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import {
  calendarColorsSchema,
  calendarSwatchSchema,
  calendarSwatches,
} from "./schema";
import "./filter-i18n";

type ColorKey = Exclude<keyof CalendarColors, "version">;
type PaletteDraft = {
  base: CalendarColors;
  changed: Partial<Pick<CalendarColors, ColorKey>>;
};

const statusMessages = {
  saved: "calendarColorsSaved",
  failed: "calendarColorsFailed",
  conflict: "calendarColorsConflict",
  refreshed: "calendarColorsRefreshed",
} as const;

/** Persist private-event, assignment and light customer-event colors independently for this actor. */
export function CalendarColorPreferences({
  actor,
  embedded = false,
}: {
  actor: string;
  embedded?: boolean;
}) {
  const { t } = useTranslation("calendarFilter");
  const online = useOnline();
  const cache = useQueryClient();
  const options = calendarColorsQuery(actor);
  const query = useQuery(options);
  const [edits, setDraft] = useState<PaletteDraft | null>(null);
  const draft = edits ? { ...edits.base, ...edits.changed } : query.data;
  const [notice, setNotice] = useState<keyof typeof statusMessages | null>(
    null,
  );
  const conflicted = notice === "conflict";
  const save = useMutation({
    mutationFn: async () => {
      if (!online) throw new Error("offline");
      if (!draft || !query.data) throw new Error("colors_unavailable");
      const { data, error } = await db().rpc(
        "save_my_calendar_color_preferences",
        {
          p_expected_version: draft.version,
          p_personal_event_color: draft.personal_event_color,
          p_assignment_event_color: draft.assignment_event_color,
          p_customer_event_color: draft.customer_event_color,
        },
      );
      if (error) throw error;
      return calendarColorsSchema.parse(data);
    },
    onSuccess: (value) => {
      cache.setQueryData(options.queryKey, value);
      setDraft(null);
      setNotice("saved");
    },
    onError: (error) =>
      setNotice(
        error &&
          typeof error === "object" &&
          "code" in error &&
          (error.code === "PT409" || error.code === "40001")
          ? "conflict"
          : "failed",
      ),
  });
  async function reloadColors() {
    const result = await query.refetch();
    if (!conflicted || !result.isSuccess) return;
    // A fresh version carries untouched swatches from the server. Keep only
    // the user's explicit edits and wait for a new confirmation before saving.
    setDraft(
      (current) => current && { base: result.data, changed: current.changed },
    );
    setNotice("refreshed");
  }

  const content = (
    <>
      {query.isPending ? (
        <Loading />
      ) : query.isError || !query.data || !draft ? (
        <ErrorState retry={() => void reloadColors()} />
      ) : (
        <form
          className="calendar-color-form"
          onSubmit={(event) => {
            event.preventDefault();
            if (!online || save.isPending || conflicted || !edits) return;
            setNotice(null);
            save.mutate();
          }}
        >
          <p className="muted">{t("calendarColorsHelp")}</p>
          {(
            [
              ["personal_event_color", "personalColor"],
              ["assignment_event_color", "assignmentColor"],
              ["customer_event_color", "customerColor"],
            ] as const
          ).map(([key, label]) => (
            <Field key={key} id={`calendar-${key}`} label={t(label)}>
              <select
                value={draft[key]}
                disabled={save.isPending || conflicted}
                onChange={(event) => {
                  const value = calendarSwatchSchema.parse(
                    event.currentTarget.value,
                  );
                  setNotice(null);
                  setDraft((current) => {
                    const base = current?.base ?? query.data;
                    if (!base) return current;
                    const changed = { ...current?.changed };
                    if (base[key] === value) delete changed[key];
                    else changed[key] = value;
                    return Object.keys(changed).length
                      ? { base, changed }
                      : null;
                  });
                }}
              >
                {Object.entries(calendarSwatches).map(([value, label]) => (
                  <option key={value} value={value}>
                    {t(label)}
                  </option>
                ))}
              </select>
            </Field>
          ))}
          {notice && (
            <Notice
              kind={
                notice === "saved" || notice === "refreshed"
                  ? "success"
                  : "error"
              }
            >
              {t(statusMessages[notice])}
            </Notice>
          )}
          <div className="form-actions">
            {conflicted && (
              <Button
                type="button"
                variant="secondary"
                disabled={!online || query.isFetching}
                onClick={() => void reloadColors()}
              >
                {t("calendarColorsReload")}
              </Button>
            )}
            <Button
              type="submit"
              disabled={!online || save.isPending || conflicted || !edits}
            >
              {save.isPending
                ? t("calendarColorsSaving")
                : t("calendarColorsSave")}
            </Button>
          </div>
        </form>
      )}
    </>
  );
  if (embedded)
    return (
      <div className="calendar-color-preferences">
        <h3>{t("calendarColors")}</h3>
        {content}
      </div>
    );
  return (
    <details className="panel calendar-color-preferences">
      <summary>{t("calendarColors")}</summary>
      {content}
    </details>
  );
}
