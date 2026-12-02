/**
 * Live-tour navigation filtering and best-effort progress storage per actor and browser tab.
 * Stored progress is validated against the public catalog; current capabilities filter stops.
 */
import { type GuideModule, guideModules } from "./catalog";
import { financeWorkspaceAccess } from "../../app/finance-access";
import { hasTeachingRole } from "../auth/internal-capabilities";

/** Progress stores only a status and catalog ID; it contains no private record or access grant. */
export type TourState = {
  status: "idle" | "active" | "paused" | "completed";
  step: string;
};
export const initialTour: TourState = { status: "idle", step: "home" };

// These are navigation hints only. Every destination retains its normal server
// permissions and own authoritative mutation confirmation.
export function permittedTourModules(
  roles: readonly string[],
  permissions: readonly string[],
): GuideModule[] {
  const finance = financeWorkspaceAccess(roles, permissions);
  return guideModules.filter((module) => {
    if (module.id === "contracts") return hasTeachingRole(roles);
    if (module.id === "finance") return finance.personal.overview;
    if (module.id === "analytics")
      return Object.values(finance).some((workspace) => workspace.analytics);
    if (module.id === "admin-people")
      return (
        permissions.includes("users.manage") &&
        permissions.includes("qualifications.verify")
      );
    if (module.path === "/admin/audit")
      return (
        permissions.includes("audit.read") ||
        permissions.includes("audit.activity.read")
      );
    return (
      (!module.roles || module.roles.some((role) => roles.includes(role))) &&
      (!module.permission || permissions.includes(module.permission))
    );
  });
}

/** Accept known statuses/catalog IDs from this actor's tab storage, falling back safely on malformed/denied storage. */
export function readTour(actor: string): TourState {
  try {
    const value: unknown = JSON.parse(
      sessionStorage.getItem(`luminovia.tour.v1.${actor}`) ?? "null",
    );
    if (
      value &&
      typeof value === "object" &&
      "status" in value &&
      "step" in value &&
      typeof value.status === "string" &&
      ["idle", "active", "paused", "completed"].includes(value.status) &&
      typeof value.step === "string" &&
      guideModules.some((module) => module.id === value.step)
    )
      return { status: value.status as TourState["status"], step: value.step };
  } catch {
    // Restricted browser storage must not prevent guidance or private routes.
  }
  return initialTour;
}

/** Persist non-sensitive progress best-effort; navigation remains usable when storage is denied. */
export function storeTour(actor: string, state: TourState) {
  try {
    sessionStorage.setItem(`luminovia.tour.v1.${actor}`, JSON.stringify(state));
  } catch {
    // In-memory navigation still works when storage is unavailable.
  }
}
