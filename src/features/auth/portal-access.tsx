/** Gate operational routes using current database membership, never editable Auth metadata. */
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ErrorState, Loading, Notice } from "../../components/common";
import { readFailure } from "../../lib/database-errors";
import { db } from "../../lib/supabase";
import { useAuth } from "./auth-context";
import { Password } from "./password";
import { SignOutButton } from "./sign-out-button";
import { AuthenticatorGate, authenticatorRequired } from "./authenticator";
import { sessionCacheBoundary } from "./session-cache-boundary";
import { useOnline } from "../../lib/online";
import { OfflineSchedule } from "../calendar/offline";
import { portalInternalEdition } from "../../lib/installation-brand";
import type { ReactNode } from "react";

export function PortalAccess({
  children,
  stayAfterSetup,
}: {
  children: ReactNode;
  stayAfterSetup?: boolean;
}) {
  const { session } = useAuth();
  const { t, i18n } = useTranslation();
  const online = useOnline();
  const actor = session!.user.id;
  const boundary = sessionCacheBoundary(session?.access_token);
  const access = useQuery({
    queryKey: ["portal-access", actor, ...(boundary ? [boundary] : [])],
    enabled: online,
    queryFn: async () => {
      const { data, error, status } = await db().rpc("portal_access");
      if (error?.code === "PT428") return "password-setup" as const;
      if (error?.code === authenticatorRequired)
        return "authenticator" as const;
      // The REST pre-request gate deliberately returns 42501 for retired roles.
      if (error?.code === "42501") return false;
      if (error) {
        if (typeof status === "number" && !("status" in error)) {
          throw Object.assign(
            new Error(error.message ?? "portal_access_failed"),
            { code: error.code, status },
          );
        }
        throw error;
      }
      return data === true;
    },
    refetchInterval: 30000,
  });
  // A cold offline launch cannot check the REST gate. Only the opted-in
  // snapshot for this native session may render until live access is known.
  if (portalInternalEdition && !online && access.data === undefined)
    return (
      <main className="main-content">
        <Notice>{t("calendarSubscriptions:offlineProfileUnavailable")}</Notice>
        <OfflineSchedule key={actor} actor={actor} zone="UTC" minimal />
      </main>
    );
  const failure = access.isError ? readFailure(access.error) : undefined;
  const accessDenied =
    failure?.key === "readForbidden" || failure?.key === "readSession";
  if (access.isPending) return <Loading />;
  if (access.isError && (access.data === undefined || accessDenied))
    return (
      <ErrorState error={access.error} retry={() => void access.refetch()} />
    );
  if (access.data === "password-setup")
    return (
      <Password
        onSetupComplete={access.refetch}
        stayAfterSetup={stayAfterSetup}
      />
    );
  if (access.data === "authenticator")
    return <AuthenticatorGate actor={actor} onVerified={access.refetch} />;
  if (!access.data) {
    const de = i18n.language.startsWith("de");
    return (
      <main className="auth-page">
        <Notice kind="error">
          {portalInternalEdition
            ? de
              ? "Dieses Portal ist für Unternehmen, Dozent:innen und das Luminovia-Team bestimmt. Dein Konto hat keinen Portalzugriff."
              : "This portal is for companies, lecturers and the Luminovia team. Your account does not have portal access."
            : de
              ? "Dein Konto hat keinen Zugang zu dieser Akademie."
              : "Your account does not have access to this academy."}
        </Notice>
        <SignOutButton />
      </main>
    );
  }
  return children;
}
