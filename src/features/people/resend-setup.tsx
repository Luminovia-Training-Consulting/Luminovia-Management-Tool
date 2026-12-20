import {
  useIsMutating,
  useMutation,
  useQueryClient,
} from "@tanstack/react-query";
import { Mail } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { useOnline } from "../../lib/online";
import {
  accountRequest,
  type AccountList,
  type AccountPerson,
} from "../accounts/api";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import { awaitingSetup, peopleDirectoryQuery, type PersonSummary } from "./api";
import "./i18n";

type Source =
  | { person: PersonSummary; search: string; topic: string }
  | { account: AccountPerson };

function eligible(account: AccountPerson) {
  return (
    account.active &&
    account.can_assign_roles &&
    account.can_resend_setup === true &&
    Boolean(account.email?.trim()) &&
    account.roles.length > 0 &&
    account.roles.every((role) =>
      [
        "lecturer",
        "senior_lecturer",
        "client",
        "participant",
        "guest",
        "management",
      ].includes(role),
    )
  );
}

/** Use the worker's existing setup-mail redirect. No invitation token or email in the directory cache. */
export function ResendSetup(source: Source) {
  const { t } = useTranslation("people");
  const { session } = useAuth();
  const client = useQueryClient();
  const online = useOnline();
  const id = "person" in source ? source.person.id : source.account.id;
  const available =
    !!session &&
    session.user.id !== id &&
    ("person" in source
      ? awaitingSetup(source.person)
      : eligible(source.account));
  const mutationKey = ["resend-setup", session?.user.id, id];
  const pending = useIsMutating({ mutationKey, exact: true }) > 0;
  const send = useMutation({
    mutationKey,
    retry: false,
    mutationFn: async () => {
      if (!session || !available) throw new Error("setup_unavailable");
      const actor = session.user.id;
      if ("person" in source) {
        const rows = await client.fetchQuery({
          ...peopleDirectoryQuery(actor, source.search, source.topic),
          staleTime: 0,
        });
        const fresh = rows.find((row) => row.id === id);
        if (!fresh || !awaitingSetup(fresh))
          throw new Error("setup_unavailable");
      }
      const directory = await accountRequest<AccountList>(
        "users?q=" + encodeURIComponent(id) + "&limit=1&offset=0",
        "GET",
        undefined,
        undefined,
        session,
      );
      const target = directory.items.find((row) => row.id === id);
      if (
        !target ||
        !eligible(target) ||
        ("account" in source
          ? target.email !== source.account.email
          : !target.roles.some(
              (role) => role === "lecturer" || role === "senior_lecturer",
            ))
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
  if (!available) return null;
  if (send.isSuccess) return <small role="status">{t("setupRequested")}</small>;
  return (
    <>
      <Button
        type="button"
        variant="secondary"
        disabled={!online || pending}
        onClick={() => send.mutate()}
      >
        <Mail size={16} aria-hidden="true" />
        {t(pending ? "sendingSetup" : "resendSetup")}
      </Button>
      {send.isError && <small role="alert">{t("setupFailed")}</small>}
    </>
  );
}
