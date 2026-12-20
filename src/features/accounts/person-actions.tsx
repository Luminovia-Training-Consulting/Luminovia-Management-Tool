/** Contextual account actions use current capabilities and the existing server contracts. */
import { useState } from "react";
import { ChevronDown } from "lucide-react";
import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import { permissionsQuery } from "../../lib/queries";
import { directoryProfile } from "../../lib/session-directory";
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
      return { active: row.active };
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
      {canManageTarget ? (
        <details
          key={id}
          className="person-account-controls"
          open={status.data?.active === false}
        >
          <summary className="button button-secondary">
            {t("accountControls")}
            <ChevronDown size={16} aria-hidden="true" />
          </summary>
          <div className="page-actions">
            <Button asChild variant="ghost">
              <Link
                to={`/admin/accounts?q=${encodeURIComponent(name)}&user=${encodeURIComponent(id)}`}
              >
                {t("editAccess")}
              </Link>
            </Button>
            {status.isSuccess && (
              <AccountActivationAction
                actor={actor}
                id={id}
                name={name}
                active={status.data.active}
              />
            )}
            <PermanentDeleteAction kind="account" id={id} label={name} />
          </div>
        </details>
      ) : (
        id !== actor && (
          <PermanentDeleteAction kind="account" id={id} label={name} />
        )
      )}
    </>
  );
}
