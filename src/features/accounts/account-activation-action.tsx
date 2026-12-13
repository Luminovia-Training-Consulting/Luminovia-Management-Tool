/** Reuse the same reviewed account activation workflow in profiles and account administration. */
import { useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { Notice } from "../../components/common";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import "./i18n";

export function AccountActivationAction({
  actor,
  id,
  name,
  active,
}: {
  actor: string;
  id: string;
  name: string;
  active: boolean;
}) {
  const { t } = useTranslation("accounts");
  const common = useTranslation().t;
  const online = useOnline();
  const cache = useQueryClient();
  const [reviewed, setReviewed] = useState<boolean>();
  const statusChanged = reviewed !== undefined && reviewed !== active;
  const mutation = useMutation({
    mutationFn: async (nextActive: boolean) => {
      requireOnline();
      const { error } = await db().rpc("set_user_active", {
        p_user_id: id,
        p_active: nextActive,
      });
      if (error) throw error;
    },
    onSuccess: async (_result, nextActive) => {
      cache.setQueryData(["person-account-status", actor, id], {
        active: nextActive,
      });
      setReviewed(undefined);
      await cache.invalidateQueries();
    },
  });
  return (
    <>
      <Button
        variant={active ? "danger" : "secondary"}
        disabled={!online || mutation.isPending}
        onClick={() => {
          mutation.reset();
          setReviewed(active);
        }}
      >
        {common(active ? "peopleDeactivate" : "peopleActivate")}
      </Button>
      <Dialog
        open={reviewed !== undefined}
        closeDisabled={mutation.isPending}
        onOpenChange={(open) => {
          if (!open) setReviewed(undefined);
        }}
        title={common(reviewed ? "peopleDeactivate" : "peopleActivate")}
        description={name}
      >
        {statusChanged ? (
          <Notice kind="error">{t("statusChanged")}</Notice>
        ) : (
          <p>{t("statusHint")}</p>
        )}
        <Button
          disabled={!online || mutation.isPending || statusChanged}
          variant={reviewed ? "danger" : "secondary"}
          onClick={() => {
            if (reviewed !== undefined && !statusChanged)
              mutation.mutate(!reviewed);
          }}
        >
          {t("confirmStatus")}
        </Button>
        {mutation.isError && <Notice kind="error">{t("error")}</Notice>}
      </Dialog>
    </>
  );
}
