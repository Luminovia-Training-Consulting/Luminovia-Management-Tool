/** A confirmed, version-checked switch for internal LMS operating availability. */
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import {
  ErrorState,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import { PageNotFound } from "../../components/page-not-found";
import { Button } from "../../components/ui/button";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { useAuth } from "../auth/auth-context";
import { matchesNativeSession } from "../auth/session-cache-boundary";
import { internalLmsAvailabilityKey } from "../learning/platform-lms-access";

const settingsSchema = z.object({
  enabled: z.boolean(),
  version: z.number().int().nonnegative(),
});
type Settings = z.infer<typeof settingsSchema>;

export function PlatformLmsSettings() {
  const { i18n, t } = useTranslation();
  const { session } = useAuth();
  const actor = session?.user.id;
  const online = useOnline();
  const client = useQueryClient();
  const key = ["platform-lms-settings", actor];
  const [selection, select] = useState<boolean>();
  const de = i18n.language.startsWith("de");
  const word = (german: string, english: string) => (de ? german : english);
  const settings = useQuery({
    queryKey: key,
    enabled: online && Boolean(session),
    retry: false,
    refetchOnMount: "always",
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("platform_lms_settings")
        .abortSignal(signal);
      if (error) throw error;
      return settingsSchema.parse(data);
    },
  });
  const update = useMutation({
    mutationFn: async (change: Settings) => {
      requireOnline();
      const { data: current, error: sessionError } =
        await db().auth.getSession();
      if (
        sessionError ||
        !session ||
        !matchesNativeSession(session, current.session)
      )
        throw new Error("actor_changed");
      const { data, error } = await db().rpc("set_platform_lms_enabled", {
        p_enabled: change.enabled,
        p_expected_version: change.version,
      });
      if (error) throw error;
      return settingsSchema.parse(data);
    },
    onSuccess: async (saved) => {
      // The confirmed flag is public to this installation. Update the routes
      // before waiting for a private account-session refresh.
      await client.cancelQueries({ queryKey: internalLmsAvailabilityKey });
      client.setQueryData(internalLmsAvailabilityKey, saved.enabled);
      const { data: current, error } = await db().auth.getSession();
      if (!error && session && matchesNativeSession(session, current.session))
        client.setQueryData(key, saved);
      select(undefined);
      void client.invalidateQueries({
        predicate: ({ queryKey }) =>
          queryKey[0] !== "platform-lms-settings" &&
          queryKey[0] !== internalLmsAvailabilityKey[0],
      });
    },
  });
  if (
    !session ||
    (settings.isError && isDatabasePermissionDenied(settings.error))
  )
    return <PageNotFound />;

  const title = word("Lernplattform (LMS)", "Learning platform (LMS)");
  const state = settings.data;
  const selected = selection ?? state?.enabled ?? true;
  return (
    <>
      <PageHeading
        title={title}
        description={word(
          "Verfügbarkeit von Kursmaterial, Zusammenarbeit und LMS-Analysen für diese Installation.",
          "Availability of course materials, collaboration and LMS analytics for this installation.",
        )}
      />
      {!online ? (
        <Notice>{t("offline")}</Notice>
      ) : settings.isPending ? (
        <Loading />
      ) : settings.isError ? (
        <ErrorState retry={() => void settings.refetch()} />
      ) : (
        state && (
          <section className="panel stack" aria-label={title}>
            <div className="form-actions">
              <label className="checkbox-row">
                <input
                  type="checkbox"
                  role="switch"
                  checked={selected}
                  disabled={update.isPending || settings.isFetching}
                  onChange={(event) => {
                    update.reset();
                    select(event.currentTarget.checked);
                  }}
                />
                {word(
                  "LMS für die Plattform einschalten",
                  "Enable the LMS for the platform",
                )}
              </label>
              <span className="badge" role="status">
                {state.enabled
                  ? word("Aktiv", "Active")
                  : word("Deaktiviert", "Disabled")}
              </span>
            </div>
            <p>
              {word(
                "Bei ausgeschaltetem LMS bleiben Kurs- und Auftragsplanung verfügbar. Kursmaterial, Zusammenarbeit und LMS-Analysen werden für alle Unternehmen pausiert. Gespeicherte Daten und Freigaben bleiben erhalten.",
                "While the LMS is off, course and assignment planning remain available. Materials, collaboration and LMS analytics are paused for every company. Saved data and entitlements are preserved.",
              )}
            </p>
            <div className="form-actions">
              <Button
                type="button"
                disabled={
                  selected === state.enabled ||
                  settings.isFetching ||
                  update.isPending
                }
                variant={selected ? "default" : "danger"}
                onClick={() =>
                  update.mutate({ enabled: selected, version: state.version })
                }
              >
                {selected
                  ? word("LMS einschalten", "Enable LMS")
                  : word("LMS ausschalten", "Disable LMS")}
              </Button>
            </div>
            {update.isSuccess && (
              <Notice kind="success">
                {word(
                  "Die Einstellung wurde gespeichert.",
                  "The setting was saved.",
                )}
              </Notice>
            )}
            {update.isError && (
              <ErrorState
                retry={() => {
                  update.reset();
                  select(undefined);
                  void settings.refetch();
                }}
              />
            )}
          </section>
        )
      )}
    </>
  );
}
