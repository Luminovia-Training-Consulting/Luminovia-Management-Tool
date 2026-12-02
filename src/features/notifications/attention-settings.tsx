import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Controller, useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useTranslation } from "react-i18next";
import { useId } from "react";
import { TimeZoneOptions } from "../../components/time-zone-options";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { requireOnline, useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import { notificationKeys } from "./api";
import {
  attentionKey,
  type AttentionPreferences,
  attentionQuery,
  attentionSchema,
  saveAttentionPreferences,
} from "./attention-api";
import {
  usePreferenceEditorData,
  usePreferenceReload,
} from "./preference-read";
import { PreferenceSaveControls } from "./preference-save-controls";
import "./attention-i18n";

function QuietHoursForm({
  actor,
  initial,
  reload,
}: {
  actor: string;
  initial: AttentionPreferences;
  reload: () => Promise<AttentionPreferences | undefined>;
}) {
  const { t } = useTranslation("attention");
  const formId = useId();
  const online = useOnline();
  const client = useQueryClient();
  const { control, register, handleSubmit, reset, formState } =
    useForm<AttentionPreferences>({
      resolver: zodResolver(attentionSchema),
      defaultValues: initial,
    });
  const save = useMutation({
    mutationFn: async (value: AttentionPreferences) => {
      requireOnline();
      return saveAttentionPreferences(value);
    },
    onSuccess: async (data) => {
      const inbox = { queryKey: notificationKeys.all(actor) };
      // An initial inbox request can still be waiting on the old preference.
      await client.cancelQueries(inbox);
      client.setQueryData(attentionKey(actor), data);
      reset(data);
      await client.invalidateQueries(inbox);
    },
  });
  const recovery = usePreferenceReload(reload, reset, save.reset);
  const pending = save.isPending || recovery.isPending;
  return (
    <form
      className="panel notification-preferences"
      onSubmit={handleSubmit((value) => {
        if (online && !pending) save.mutate(value);
      })}
    >
      <input type="hidden" {...register("version", { valueAsNumber: true })} />
      <fieldset disabled={pending}>
        <legend>{t("title")}</legend>
        <p>{t("help")}</p>
        <label className="notification-preference">
          <input type="checkbox" {...register("enabled")} />
          <span>{t("enabled")}</span>
        </label>
        <div className="attention-time-fields">
          <Field id={`${formId}-start`} label={t("start")}>
            <input type="time" step={60} required {...register("start_time")} />
          </Field>
          <Field id={`${formId}-end`} label={t("end")}>
            <input type="time" step={60} required {...register("end_time")} />
          </Field>
          <Controller
            control={control}
            name="time_zone"
            render={({ field }) => (
              <Field id={`${formId}-zone`} label={t("zone")}>
                <select required {...field}>
                  <TimeZoneOptions current={field.value} />
                </select>
              </Field>
            )}
          />
        </div>
        <p>{t("interval")}</p>
      </fieldset>
      {Object.keys(formState.errors).length > 0 && (
        <Notice kind="error">{t("invalid")}</Notice>
      )}
      <PreferenceSaveControls
        namespace="attention"
        online={online}
        dirty={formState.isDirty}
        save={save}
        reload={recovery}
      />
    </form>
  );
}

export function QuietHoursSettings() {
  const { t } = useTranslation("attention");
  const actor = useAuth().session!.user.id;
  const query = useQuery(attentionQuery(actor));
  const preferences = usePreferenceEditorData(query);
  return (
    <section className="attention-settings" aria-label={t("title")}>
      {query.isPending ? (
        <Loading />
      ) : !preferences ? (
        <>
          <h2>{t("title")}</h2>
          <ErrorState retry={() => void query.refetch()} />
        </>
      ) : (
        <>
          {query.isError && <ErrorState retry={() => void query.refetch()} />}
          <QuietHoursForm
            key={actor}
            actor={actor}
            initial={preferences}
            reload={async () => {
              const result = await query.refetch();
              return result.isSuccess ? result.data : undefined;
            }}
          />
        </>
      )}
    </section>
  );
}
