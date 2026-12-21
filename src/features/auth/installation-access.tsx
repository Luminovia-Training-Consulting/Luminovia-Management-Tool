/** Open a customer app only after its own backend confirms edition and readiness. */
import { useEffect, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ErrorState, Loading, Notice } from "../../components/common";
import { readFailure } from "../../lib/database-errors";
import { db } from "../../lib/supabase";
import { installationBrand } from "../../lib/installation-brand";
import { useOnline } from "../../lib/online";
import { Password } from "./password";
import { SignOutButton } from "./sign-out-button";
import { AuthenticatorGate, authenticatorRequired } from "./authenticator";
import { sessionCacheBoundary } from "./session-cache-boundary";
import { useAuth } from "./auth-context";
import { academyPremiumContext } from "./academy-lms-package";

type CourseAccess = "active" | "grace";

/** Re-enter through a fresh caller proof after an offline period or actor change. */
export function AcademyCourseAccess({
  actor,
  children,
  onWriteAccessLost,
  stayAfterSetup,
}: {
  actor: string;
  children: (access: CourseAccess) => ReactNode;
  onWriteAccessLost?: () => void;
  stayAfterSetup?: boolean;
}) {
  const online = useOnline();
  const { i18n } = useTranslation();
  if (!online)
    return (
      <Notice>
        {i18n.language.startsWith("de")
          ? "Verbinde dich mit dem Internet, um diese Akademie zu öffnen."
          : "Connect to the internet to open this academy."}
      </Notice>
    );
  return (
    <OnlineAcademyCourseAccess
      key={actor}
      actor={actor}
      onWriteAccessLost={onWriteAccessLost}
      stayAfterSetup={stayAfterSetup}
    >
      {children}
    </OnlineAcademyCourseAccess>
  );
}

function OnlineAcademyCourseAccess({
  actor,
  children,
  onWriteAccessLost,
  stayAfterSetup,
}: {
  actor: string;
  children: (access: CourseAccess) => ReactNode;
  onWriteAccessLost?: () => void;
  stayAfterSetup?: boolean;
}) {
  const { i18n } = useTranslation();
  const { session } = useAuth();
  const boundary = sessionCacheBoundary(session?.access_token);
  const de = i18n.language.startsWith("de");
  const query = useQuery({
    queryKey: [
      "academy-course-access",
      installationBrand.installationId,
      actor,
      ...(boundary ? [boundary] : []),
    ],
    staleTime: 0,
    gcTime: 0,
    refetchOnMount: "always",
    refetchInterval: 10_000,
    retry: false,
    queryFn: async ({
      signal,
    }): Promise<
      | { access: CourseAccess; premium: boolean }
      | "password-setup"
      | "authenticator"
      | null
    > => {
      const { data, error, status } = await db()
        .rpc("installation_capabilities")
        .abortSignal(signal);
      if (error?.code === "PT428") return "password-setup";
      if (error?.code === authenticatorRequired) return "authenticator";
      if (error) {
        if (typeof status === "number" && !("status" in error)) {
          throw Object.assign(
            new Error(error.message ?? "installation_capabilities_failed"),
            { code: error.code, status },
          );
        }
        throw error;
      }
      if (
        !data ||
        !installationBrand.installationId ||
        data.installation_id !== installationBrand.installationId ||
        data.edition !== installationBrand.edition ||
        (data.edition !== "customer-managed" &&
          data.edition !== "customer-self-hosted") ||
        (data.licence_status !== "active" && data.licence_status !== "grace") ||
        data.marketplace_available !== false ||
        data.company_premium_switch_available !== false
      )
        return null;
      // Dedicated PostgREST evaluates the caller and exact operator-selected
      // course release before this RPC can return true.
      const access = await db().rpc("portal_access").abortSignal(signal);
      if (access.error?.code === "PT428") return "password-setup";
      if (access.error?.code === authenticatorRequired) return "authenticator";
      if (access.error?.code === "42501") return null;
      if (access.error) {
        if (typeof access.status === "number" && !("status" in access.error)) {
          throw Object.assign(
            new Error(access.error.message ?? "portal_access_failed"),
            { code: access.error.code, status: access.status },
          );
        }
        throw access.error;
      }
      return access.data === true
        ? {
            access: data.licence_status,
            premium: data.academy_standard_only !== true,
          }
        : null;
    },
  });
  const failure = query.isError ? readFailure(query.error) : undefined;
  const accessDenied =
    failure?.key === "readForbidden" || failure?.key === "readSession";
  const writeAccessLost =
    (query.isSuccess &&
      (typeof query.data !== "object" || query.data?.access !== "active")) ||
    accessDenied;
  useEffect(() => {
    if (query.isFetchedAfterMount && writeAccessLost) onWriteAccessLost?.();
  }, [onWriteAccessLost, query.isFetchedAfterMount, writeAccessLost]);

  if (query.isPending || (query.isFetching && !query.isFetchedAfterMount))
    return <Loading />;
  if (query.isError && (query.data === undefined || accessDenied))
    return (
      <ErrorState error={query.error} retry={() => void query.refetch()} />
    );
  if (query.data === "password-setup")
    return (
      <Password
        onSetupComplete={query.refetch}
        stayAfterSetup={stayAfterSetup}
      />
    );
  if (query.data === "authenticator")
    return <AuthenticatorGate actor={actor} onVerified={query.refetch} />;
  if (!query.data)
    return (
      <main className="auth-page">
        <Notice kind="error">
          {de
            ? "Der Kursbereich dieser Akademie ist nicht freigegeben. Wende dich an die Administration deiner Akademie."
            : "This academy’s course area is unavailable. Contact your academy administrator."}
        </Notice>
        <SignOutButton />
      </main>
    );
  return (
    <academyPremiumContext.Provider value={query.data.premium}>
      {children(query.data.access)}
    </academyPremiumContext.Provider>
  );
}
