import { hasTeachingRole } from "../features/auth/internal-capabilities";

export const financeRoots = {
  personal: "/finance",
  company: "/client/finance",
  staff: "/admin/finance",
} as const;

export type FinanceScope = keyof typeof financeRoots;

/** Capabilities carried by the active finance workspace to its pages. */
export type FinanceWorkspaceOutlet = {
  financeExports: boolean;
  lecturerFinance: { gross: boolean } | null;
};

export function financeWorkspaceAccess(
  roles: readonly string[] | undefined,
  permissions: readonly string[] | undefined,
) {
  const teaching = hasTeachingRole(roles);
  const company = roles?.includes("client") ?? false;
  const management =
    roles?.some((role) => role === "admin" || role === "management") ?? false;
  const can = (permission: string) =>
    permissions?.includes(permission) ?? false;
  const overview =
    management && (can("finance.manage") || can("finance.gross.read"));
  const analytics = management && (can("finance.manage") || can("jobs.manage"));
  const incoming =
    can("finance.gross.read") ||
    (roles?.includes("management") === true &&
      can("jobs.manage") &&
      can("organisations.manage"));

  return {
    personal: {
      overview: teaching,
      accounting: teaching,
      incoming: false,
      exports: teaching,
      analytics: teaching,
      learning: teaching,
    },
    company: {
      overview: false,
      accounting: company,
      incoming: false,
      exports: company,
      analytics: company,
      learning: company,
    },
    staff: {
      overview,
      accounting: overview,
      incoming,
      exports: overview,
      analytics,
      lecturerFinance: management && can("finance.manage"),
      learning: management && (analytics || can("courses.manage")),
    },
  };
}
