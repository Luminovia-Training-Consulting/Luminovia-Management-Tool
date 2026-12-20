import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { useOnline } from "../../lib/online";
import { accountRequest, type AccountList } from "../accounts/api";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import { awaitingSetup, peopleDirectoryQuery, type PersonSummary } from "./api";

/** Use the worker's existing setup-mail redirect. No invitation token or email in the directory cache. */
export function ResendSetup({
  person,
  search,
  topic,
}: {
  person: PersonSummary;
  search: string;
  topic: string;
}) {
  const { t } = useTranslation("people");
  const { session } = useAuth();
  const client = useQueryClient();
  const online = useOnline();
  const send = useMutation({
    retry: false,
    mutationFn: async () => {
      if (!session || session.user.id === person.id || !awaitingSetup(person))
        throw new Error("setup_unavailable");
      const actor = session.user.id;
      const rows = await client.fetchQuery({
        ...peopleDirectoryQuery(actor, search, topic),
        staleTime: 0,
      });
      const fresh = rows.find((row) => row.id === person.id);
      if (!fresh || !awaitingSetup(fresh)) throw new Error("setup_unavailable");
      const directory = await accountRequest<AccountList>(
        "users?q=" + encodeURIComponent(person.id) + "&limit=1&offset=0",
        "GET",
        undefined,
        undefined,
        session,
      );
      const target = directory.items.find((row) => row.id === person.id);
      if (
        !target?.active ||
        !target.can_assign_roles ||
        !target.email ||
        !target.roles.some(
          (role) => role === "lecturer" || role === "senior_lecturer",
        )
      )
        throw new Error("setup_unavailable");
      const checked = await checkedMutationSession(actor, session);
      const { error } = await checked.client.auth.resetPasswordForEmail(
        target.email,
        {
          redirectTo: window.location.origin + "/auth/callback?setup=1",
        },
      );
      if (error) throw new Error("setup_unavailable");
    },
  });
  if (!session || session.user.id === person.id || !awaitingSetup(person))
    return null;
  if (send.isSuccess) return <small role="status">{t("setupRequested")}</small>;
  return (
    <>
      <Button
        type="button"
        variant="secondary"
        disabled={!online || send.isPending}
        onClick={() => send.mutate()}
      >
        {t("resendSetup")}
      </Button>
      {send.isError && <small role="alert">{t("setupFailed")}</small>}
    </>
  );
}
