const roles = [
  "admin",
  "management",
  "senior_lecturer",
  "lecturer",
  "client",
  "participant",
  "guest",
];
const uuid = (value: unknown) =>
  typeof value === "string" &&
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value);
const object = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === "object" && !Array.isArray(value);

export function roleCommand(
  target: string,
  payload: Record<string, unknown>,
): { name: string; args: Record<string, unknown> } | null {
  if (!uuid(target)) return null;
  if (
    Object.keys(payload).some((key) =>
      !["roles", "expected_roles", "organisation_id", "participant_placement"]
        .includes(key)
    ) ||
    (payload.organisation_id !== undefined && !uuid(payload.organisation_id)) ||
    !Array.isArray(payload.roles) || payload.roles.length < 1 ||
    payload.roles.length > 7 ||
    payload.roles.some((role) => !roles.includes(role as string))
  ) return null;
  const placement = payload.participant_placement;
  if (
    placement !== undefined && (
      !payload.roles.includes("participant") || !object(placement) ||
      Object.keys(placement).some((key) =>
        !["organisation_id", "class_id"].includes(key)
      ) ||
      !uuid(placement.organisation_id) ||
      (placement.class_id != null && !uuid(placement.class_id))
    )
  ) return null;
  const expectedRoles = payload.expected_roles;
  if (expectedRoles !== undefined) {
    if (
      !Array.isArray(expectedRoles) || expectedRoles.length > 7 ||
      expectedRoles.some((role) => !roles.includes(role as string))
    ) return null;
    return {
      name: "set_account_roles_checked",
      args: {
        p_user_id: target,
        p_roles: payload.roles,
        p_expected_roles: expectedRoles,
        ...(payload.organisation_id === undefined
          ? {}
          : { p_organisation_id: payload.organisation_id }),
        ...(placement === undefined ? {} : {
          p_participant_organisation_id: placement.organisation_id,
          p_participant_class_id: placement.class_id ?? null,
        }),
      },
    };
  }
  if (placement !== undefined) {
    return {
      name: "set_roles_with_participant_company",
      args: {
        p_user_id: target,
        p_roles: payload.roles,
        p_organisation_id: placement.organisation_id,
        p_class_id: placement.class_id ?? null,
        p_client_organisation_id: payload.organisation_id ?? null,
      },
    };
  }
  const name = payload.organisation_id === undefined
    ? "set_account_roles"
    : "set_account_roles_with_organisation";
  return {
    name,
    args: {
      p_user_id: target,
      p_roles: payload.roles,
      ...(payload.organisation_id === undefined
        ? {}
        : { p_organisation_id: payload.organisation_id }),
    },
  };
}
