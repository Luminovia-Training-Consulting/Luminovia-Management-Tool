/** Edit only server-authorized basic account fields with optimistic concurrency. */
import { useId, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { db } from "../../lib/supabase";
import { requireOnline, useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { TimeZoneOptions } from "../../components/time-zone-options";
import { LanguageOptions } from "../../components/language-options";
import { Dialog } from "../../components/ui/dialog";
import { validZone } from "../../lib/dates";
import {
  type ManagedProfile,
  loadManagedProfile,
  loadCompanyParticipantProfile,
  profileOperationKey,
  profileReadKey,
  useManagedProfileBusy,
} from "./managed-profile-api";
import "./i18n";

function Form({
  actor,
  id,
  initial,
  organisationId,
  close,
}: {
  actor: string;
  id: string;
  initial: ManagedProfile;
  organisationId?: string;
  close: () => void;
}) {
  const { t } = useTranslation("accounts");
  const common = useTranslation().t;
  const fieldId = useId();
  const online = useOnline();
  const cache = useQueryClient();
  const [values, setValues] = useState(initial);
  const [expected, setExpected] = useState(initial);
  const [invalid, setInvalid] = useState(false);
  const operationKey = profileOperationKey(actor, id, organisationId);
  const mutation = useMutation({
    mutationKey: operationKey,
    mutationFn: async () => {
      requireOnline();
      const fields = { p_user_id: id, p_payload: values, p_expected: expected };
      const result = organisationId
        ? await db().rpc("save_company_participant_profile", {
            ...fields,
            p_organisation_id: organisationId,
          })
        : await db().rpc("save_managed_profile", fields);
      if (result.error) throw result.error;
    },
    onSuccess: () => {
      void cache.invalidateQueries();
      close();
    },
  });
  const refresh = useMutation({
    mutationKey: operationKey,
    mutationFn: async () => {
      requireOnline();
      const latest = organisationId
        ? await loadCompanyParticipantProfile(id, organisationId)
        : await loadManagedProfile(id);
      if (!latest) throw new Error("not_found");
      return latest;
    },
    onSuccess: (latest) => {
      cache.setQueryData(profileReadKey(actor, id, organisationId), latest);
      // Rebase changed fields while keeping concurrent changes to untouched fields.
      setValues((draft) => ({
        display_name:
          draft.display_name === expected.display_name
            ? latest.display_name
            : draft.display_name,
        locale: draft.locale === expected.locale ? latest.locale : draft.locale,
        time_zone:
          draft.time_zone === expected.time_zone
            ? latest.time_zone
            : draft.time_zone,
      }));
      setExpected(latest);
      mutation.reset();
    },
  });
  const busy = mutation.isPending || refresh.isPending;
  const conflict =
    mutation.error &&
    typeof mutation.error === "object" &&
    "code" in mutation.error &&
    mutation.error.code === "40001";
  return (
    <form
      aria-busy={busy}
      onSubmit={(event) => {
        event.preventDefault();
        if (!online || busy || conflict) return;
        if (!values.display_name.trim() || !validZone(values.time_zone)) {
          setInvalid(true);
          return;
        }
        setInvalid(false);
        mutation.mutate();
      }}
    >
      <Field id={`${fieldId}-name`} label={common("displayName")}>
        <input
          id={`${fieldId}-name`}
          required
          maxLength={120}
          disabled={busy}
          value={values.display_name}
          onChange={(e) =>
            setValues({ ...values, display_name: e.target.value })
          }
        />
      </Field>
      <Field id={`${fieldId}-locale`} label={t("profileLanguage")}>
        <select
          id={`${fieldId}-locale`}
          value={values.locale}
          disabled={busy}
          onChange={(e) => setValues({ ...values, locale: e.target.value })}
        >
          <LanguageOptions />
        </select>
      </Field>
      <Field id={`${fieldId}-zone`} label={common("timezone")}>
        <select
          id={`${fieldId}-zone`}
          required
          disabled={busy}
          value={values.time_zone}
          onChange={(e) => setValues({ ...values, time_zone: e.target.value })}
        >
          <TimeZoneOptions current={values.time_zone} />
        </select>
      </Field>
      <div className="form-actions">
        <Button disabled={!online || busy || Boolean(conflict)}>
          {common("save")}
        </Button>
        {conflict && (
          <Button
            type="button"
            variant="secondary"
            disabled={!online || busy}
            onClick={() => refresh.mutate()}
          >
            {t("profileReload")}
          </Button>
        )}
      </div>
      {conflict && (
        <Notice kind="error">
          {t(refresh.isError ? "profileReloadFailed" : "profileConflict")}
        </Notice>
      )}
      {!conflict && (mutation.isError || invalid) && (
        <Notice kind="error">{t("profileSaveFailed")}</Notice>
      )}
      {!conflict && !mutation.isError && refresh.isSuccess && (
        <Notice>{t("profileReloaded")}</Notice>
      )}
    </form>
  );
}

export function ManagedProfileEditor({
  actor,
  id,
  close,
}: {
  actor: string;
  id: string;
  close: () => void;
}) {
  const query = useQuery({
    queryKey: profileReadKey(actor, id),
    queryFn: () => loadManagedProfile(id),
    retry: false,
  });
  if (query.isPending) return <Loading />;
  if (query.isError) return <ErrorState retry={() => void query.refetch()} />;
  return (
    <Form key={id} actor={actor} id={id} initial={query.data} close={close} />
  );
}

/** Only an eligible company relationship exposes the shared-profile editor. */
export function CompanyParticipantProfileSettings({
  actor,
  id,
  organisationId,
  name,
}: {
  actor: string;
  id: string;
  organisationId: string;
  name: string;
}) {
  const { t } = useTranslation("accounts");
  const online = useOnline();
  const [editing, setEditing] = useState(false);
  const profileBusy = useManagedProfileBusy(actor, id, organisationId);
  const profile = useQuery({
    queryKey: profileReadKey(actor, id, organisationId),
    enabled: online,
    retry: false,
    queryFn: ({ signal }) =>
      loadCompanyParticipantProfile(id, organisationId, signal),
  });
  if ((!online && !editing) || profile.isPending) return null;
  if (profile.isError)
    return <ErrorState retry={() => void profile.refetch()} />;
  if (!profile.data)
    return <p className="muted">{t("participantProfileShared")}</p>;
  return (
    <>
      <Button variant="secondary" onClick={() => setEditing(true)}>
        {t("editProfile")}
      </Button>
      <Dialog
        open={editing}
        closeDisabled={profileBusy}
        onOpenChange={setEditing}
        title={t("editProfile")}
        description={name}
      >
        {editing && (
          <Form
            actor={actor}
            id={id}
            organisationId={organisationId}
            initial={profile.data}
            close={() => setEditing(false)}
          />
        )}
      </Dialog>
    </>
  );
}
