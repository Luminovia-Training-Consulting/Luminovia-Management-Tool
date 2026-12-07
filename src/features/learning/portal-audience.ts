import { hasTeachingRole } from "../auth/internal-capabilities";

/** Portal material links and their route must use the same account-level gate. */
export function canOpenPortalMaterials(
  roles: readonly string[] | undefined,
  permissions: readonly string[] | undefined,
) {
  return (
    roles?.includes("participant") === true ||
    roles?.includes("client") === true ||
    hasTeachingRole(roles) ||
    permissions?.includes("courses.manage") === true
  );
}

/** Account-level availability for the CMS LMS; each course rechecks its own roles on read. */
export function portalLmsAccess(
  roles: readonly string[] | undefined,
  permissions: readonly string[] | undefined,
) {
  const learner = roles?.includes("participant") === true;
  const teacher = hasTeachingRole(roles);
  const company = roles?.includes("client") === true;
  const manager = permissions?.includes("courses.manage") === true;
  const manageOrganisations =
    permissions?.includes("organisations.manage") === true;
  const review = Boolean(
    roles?.some((role) =>
      ["client", "owner", "admin", "participant"].includes(role),
    ),
  );
  return {
    available:
      learner || teacher || company || manager || review || manageOrganisations,
    manageOrganisations,
    organisationClasses: company || manageOrganisations,
    organisationParticipants: company || (manageOrganisations && manager),
    learner,
    workspace: learner || teacher || company || manager,
    courseStaff: manager || teacher || company,
    programmes: manager || learner || company,
    readiness: manager || teacher,
    classLog: manager || teacher || company,
    review,
    archive: permissions?.includes("finance.manage") === true,
  };
}
