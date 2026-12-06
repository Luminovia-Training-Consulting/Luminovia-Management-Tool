/** Personal settings entry point for the account's saved dashboard layout. */
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ArrowDown, ArrowUp, Settings2 } from "lucide-react";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { Notice } from "../../components/common";
import { useOnline } from "../../lib/online";
import {
  type DashboardPreferences,
  dashboardPreferencesKey,
  dashboardPreferencesQuery,
  saveDashboardPreferences,
  type WidgetId,
} from "./personal-api";
import "./i18n";
import "./layout-settings.css";

// Retired IDs stay in the saved wire format so older layouts remain editable.
const widgetLabels: Partial<Record<WidgetId, string>> = {
  teaching_day: "teachingDay",
  followups: "followUps",
};

/** Retain the own layout draft and expected version until a confirmed save or explicit reload. */
function LayoutEditor({
  actor,
  initial,
  close,
  reload,
  trigger,
  open,
}: {
  actor: string;
  initial: DashboardPreferences;
  close: () => void;
  reload: () => Promise<DashboardPreferences | undefined>;
  trigger: HTMLButtonElement;
  open: boolean;
}) {
  const { t } = useTranslation("dashboard");
  const [draft, setDraft] = useState(initial);
  const online = useOnline();
  const client = useQueryClient();
  const save = useMutation({
    mutationFn: saveDashboardPreferences,
    onSuccess: (data) => {
      client.setQueryData(dashboardPreferencesKey(actor), data);
      close();
    },
  });
  const conflict = Boolean(
    save.error &&
    typeof save.error === "object" &&
    "code" in save.error &&
    (save.error.code === "PT409" || save.error.code === "40001"),
  );

  const visibleWidgets = draft.widget_order.flatMap((id, index) => {
    const label = widgetLabels[id];
    return label ? [{ id, index, label }] : [];
  });

  function move(index: number, target: number) {
    setDraft((value) => {
      const order = [...value.widget_order];
      [order[index], order[target]] = [order[target], order[index]];
      return { ...value, widget_order: order };
    });
  }

  return (
    <Dialog
      open={open}
      title={t("customize")}
      description={t("customizeHelp")}
      returnFocusTo={trigger}
      closeDisabled={save.isPending}
      onOpenChange={(open) => {
        if (!open && !save.isPending) close();
      }}
    >
      <form
        className="dashboard-layout-editor"
        onSubmit={(event) => {
          event.preventDefault();
          save.mutate(draft);
        }}
      >
        <fieldset disabled={save.isPending}>
          <legend className="sr-only">{t("customize")}</legend>
          <ol>
            {visibleWidgets.map(({ id, index, label }, position) => (
              <li key={id}>
                <label>
                  <input
                    type="checkbox"
                    checked={!draft.hidden_widgets.includes(id)}
                    onChange={(event) =>
                      setDraft((value) => ({
                        ...value,
                        hidden_widgets: event.target.checked
                          ? value.hidden_widgets.filter((item) => item !== id)
                          : [...value.hidden_widgets, id],
                      }))
                    }
                  />
                  {t(label)}
                </label>
                <div>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    disabled={position === 0}
                    aria-label={t("moveUp", { name: t(label) })}
                    onClick={() =>
                      move(index, visibleWidgets[position - 1].index)
                    }
                  >
                    <ArrowUp size={16} aria-hidden="true" />
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    disabled={position === visibleWidgets.length - 1}
                    aria-label={t("moveDown", { name: t(label) })}
                    onClick={() =>
                      move(index, visibleWidgets[position + 1].index)
                    }
                  >
                    <ArrowDown size={16} aria-hidden="true" />
                  </Button>
                </div>
              </li>
            ))}
          </ol>
        </fieldset>
        {save.isError && (
          <Notice kind="error">
            {t(conflict ? "layoutConflict" : "layoutError")}
          </Notice>
        )}
        {conflict && (
          <Button
            type="button"
            variant="secondary"
            onClick={() =>
              void reload().then((data) => {
                if (data) {
                  setDraft(data);
                  save.reset();
                }
              })
            }
          >
            {t("reloadLayout")}
          </Button>
        )}
        <div className="dashboard-widget-footer">
          <Button type="submit" disabled={!online || save.isPending}>
            {t("saveLayout")}
          </Button>
          <Button
            type="button"
            variant="ghost"
            disabled={save.isPending}
            onClick={close}
          >
            {t("cancelLayout")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** Open a versioned account layout editor from personal settings. */
export function DashboardCustomization({ actor }: { actor: string }) {
  const { t } = useTranslation("dashboard");
  const preferences = useQuery(dashboardPreferencesQuery(actor));
  const [editor, setEditor] = useState<{
    initial: DashboardPreferences;
    open: boolean;
    attempt: number;
    trigger: HTMLButtonElement;
  }>();
  return (
    <div className="dashboard-customize">
      <Button
        type="button"
        variant="secondary"
        aria-haspopup="dialog"
        disabled={!preferences.data || preferences.isError}
        onClick={(event) => {
          if (preferences.data) {
            const initial = preferences.data;
            const trigger = event.currentTarget;
            setEditor((current) => ({
              initial,
              trigger,
              open: true,
              attempt: (current?.attempt ?? 0) + 1,
            }));
          }
        }}
      >
        <Settings2 size={17} aria-hidden="true" />
        {t("customize")}
      </Button>
      {preferences.isError && (
        <div className="dashboard-layout-error">
          <p>{t("layoutLoadError")}</p>
          <Button variant="ghost" onClick={() => void preferences.refetch()}>
            {t("retry")}
          </Button>
        </div>
      )}
      {editor && (
        <LayoutEditor
          key={editor.attempt}
          actor={actor}
          initial={editor.initial}
          open={editor.open}
          trigger={editor.trigger}
          close={() =>
            setEditor((current) => current && { ...current, open: false })
          }
          reload={async () => {
            const result = await preferences.refetch();
            return result.isSuccess ? result.data : undefined;
          }}
        />
      )}
    </div>
  );
}
