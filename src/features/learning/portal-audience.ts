import { hasTeachingRole } from "../auth/internal-capabilities";

/** Portal material links and their route must use the same account-level gate. */
export function canOpenPortalMaterials(
  roles: readonly string[] | undefined,
  permissions: readonly string[] | undefined,
) {
  return (
    roles?.includes("participant") === true ||
    hasTeachingRole(roles) ||
    permissions?.includes("courses.manage") === true
  );
}
