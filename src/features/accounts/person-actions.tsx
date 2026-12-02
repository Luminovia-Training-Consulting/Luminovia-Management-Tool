/** Contextual account actions use current capabilities and the existing server contracts. */
import { useState } from "react";
import { Link } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import { permissionsQuery } from "../../lib/queries";
import { db } from "../../lib/supabase";
import { requireOnline, useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { Notice } from "../../components/common";
import { PermanentDeleteAction } from "../deletions/deletions";
import { ManagedProfileEditor } from "./managed-profile-editor";
import { useManagedProfileBusy } from "./managed-profile-api";
import { PersonContractAction } from "./person-contract-action";
import { PersonExpertise } from "./person-expertise";
import "./i18n";

export function PersonManagementActions({
  id,
  name,
}: {
  id: string;
  name: string;
}) {
  const { session } = useAuth();
  const actor = session!.user.id;
  const { t } = useTranslation("accounts");
  const common = useTranslation().t;
  const online = useOnline();
  const cache = useQueryClient();
  const [confirmation, setConfirmation] = useState<{
    id: string;
    active: boolean;
  }>();
  const [editProfile, setEditProfile] = useState(false);
  const profileBusy = useManagedProfileBusy(actor, id);
  const permissions = useQuery(permissionsQuery(actor));
  const canManage =
    permissions.isSuccess && permissions.data.includes("users.manage");
  const canManageTarget = canManage && id !== actor;
  const statusKey = ["person-account-status", actor, id] as const;
  const status = useQuery({
    queryKey: statusKey,
    enabled: canManageTarget,
    queryFn: async () => {
      const { data, error } = await db()
        .from("profiles")
        .select("active")
        .eq("id", id)
        .single();
      if (error) throw error;
      return data as { active: boolean };
    },
  });
  const mutation = useMutation({
    mutationFn: async (active: boolean) => {
      requireOnline();
      const { error } = await db().rpc("set_user_active", {
        p_user_id: id,
        p_active: active,
      });
      if (error) throw error;
    },
    onSuccess: async (_result, active) => {
      cache.setQueryData(statusKey, { active });
      setConfirmation(undefined);
      await cache.invalidateQueries();
    },
  });
  const accountStatus =
    canManageTarget && status.isSuccess ? status.data : undefined;
  const confirmStatus =
    canManageTarget && confirmation?.id === id ? confirmation : undefined;
  const statusChanged =
    confirmStatus &&
    accountStatus &&
    confirmStatus.active !== accountStatus.active;
  return (
    <>
      {id === actor && (
        <Button asChild variant="secondary">
          <Link to="/profile">{t("editProfile")}</Link>
        </Button>
      )}
      {canManageTarget && (
        <Button variant="secondary" onClick={() => setEditProfile(true)}>
          {t("editProfile")}
        </Button>
      )}
      <Dialog
        open={canManageTarget && editProfile}
        closeDisabled={profileBusy}
        onOpenChange={setEditProfile}
        title={t("editProfile")}
        description={name}
      >
        {canManageTarget && editProfile && (
          <ManagedProfileEditor
            actor={actor}
            id={id}
            close={() => setEditProfile(false)}
          />
        )}
      </Dialog>
      {canManageTarget && <PersonExpertise id={id} />}
      <PersonContractAction actor={actor} id={id} name={name} />
      {canManageTarget && (
        <Button asChild variant="secondary">
          <Link
            to={`/admin/accounts?q=${encodeURIComponent(name)}&user=${encodeURIComponent(id)}`}
          >
            {t("editAccess")}
          </Link>
        </Button>
      )}
      {accountStatus && (
        <Button
          variant={accountStatus.active ? "danger" : "secondary"}
          disabled={!online || mutation.isPending}
          onClick={() => {
            mutation.reset();
            setConfirmation({ id, active: accountStatus.active });
          }}
        >
          {common(accountStatus.active ? "peopleDeactivate" : "peopleActivate")}
        </Button>
      )}
      {id !== actor && (
        <PermanentDeleteAction kind="account" id={id} label={name} />
      )}
      <Dialog
        open={Boolean(confirmStatus)}
        closeDisabled={mutation.isPending}
        onOpenChange={(open) => {
          if (!open) setConfirmation(undefined);
        }}
        title={common(
          confirmStatus?.active ? "peopleDeactivate" : "peopleActivate",
        )}
        description={name}
      >
        {statusChanged ? (
          <Notice kind="error">{t("statusChanged")}</Notice>
        ) : (
          <p>{t("statusHint")}</p>
        )}
        <Button
          disabled={
            !online ||
            mutation.isPending ||
            !accountStatus ||
            Boolean(statusChanged)
          }
          variant={confirmStatus?.active ? "danger" : "secondary"}
          onClick={() => {
            if (confirmStatus && accountStatus && !statusChanged)
              mutation.mutate(!confirmStatus.active);
          }}
        >
          {t("confirmStatus")}
        </Button>
        {mutation.isError && <Notice kind="error">{t("error")}</Notice>}
      </Dialog>
    </>
  );
}
