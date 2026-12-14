/** Contextual account actions use current capabilities and the existing server contracts. */
import { useState } from "react";
import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import { permissionsQuery } from "../../lib/queries";
import { directoryProfile } from "../../lib/session-directory";
import { db } from "../../lib/supabase";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { PermanentDeleteAction } from "../deletions/deletions";
import { ManagedProfileEditor } from "./managed-profile-editor";
import { useManagedProfileBusy } from "./managed-profile-api";
import { PersonContractAction } from "./person-contract-action";
import { PersonExpertise } from "./person-expertise";
import { AccountActivationAction } from "./account-activation-action";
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
    queryFn: async ({ signal }) => {
      const row = await directoryProfile(id, false, signal);
      if (row === null) throw new Error("account_unavailable");
      if (row !== undefined) return { active: row.active };
      const { data, error } = await db()
        .from("profiles")
        .select("active")
        .eq("id", id)
        .single();
      if (error) throw error;
      return data as { active: boolean };
    },
  });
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
      {canManageTarget && status.isSuccess && (
        <AccountActivationAction
          key={id}
          actor={actor}
          id={id}
          name={name}
          active={status.data.active}
        />
      )}
      {id !== actor && (
        <PermanentDeleteAction kind="account" id={id} label={name} />
      )}
    </>
  );
}
