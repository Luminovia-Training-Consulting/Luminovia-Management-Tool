/** Compatibility validation for non-native AGS deployments. */
export function readInput(url: URL, results: boolean, uuid: RegExp) {
  const fields = results
    ? ["user_id", "after", "limit"]
    : ["resource_link_id", "resource_id", "tag", "after", "limit"];
  const params: Record<string, string | number> = {};
  for (const key of fields) {
    const values = url.searchParams.getAll(key);
    if (!values.length) continue;
    const input = values[0];
    if (
      values.length !== 1 || input.length > 500 ||
      /[\u0000-\u001f\u007f]/.test(input)
    ) return null;
    if (
      (key === "after" || key.endsWith("_id") && key !== "resource_id") &&
      !uuid.test(input)
    ) return null;
    if (key === "limit") {
      if (!/^(?:[1-9][0-9]?|1[0-9]{2}|200)$/.test(input)) return null;
      params.limit = Number(input);
    } else params[key] = input;
  }
  return params;
}

function date(value: unknown) {
  return typeof value === "string" &&
    /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?(?:Z|[+-]\d{2}:\d{2})$/i
      .test(value) &&
    Number.isFinite(Date.parse(value));
}

export function checkedBody(action: string, payload: Record<string, unknown>, canonical: string, uuid: RegExp) {
  if (action === "score") {
    return date(payload.timestamp) && typeof payload.userId === "string" &&
      uuid.test(payload.userId);
  }
  if (
    payload.id !== undefined &&
    (action === "create" || payload.id !== canonical)
  ) return false;
  return ["startDateTime", "endDateTime"].every((name) =>
    payload[name] == null || payload[name] === "" || date(payload[name])
  );
}

export function legacyPage(
  records: Record<string, unknown>[],
  limit: number,
  key: string,
) {
  const page = records.slice(0, limit);
  const next = records.length > limit ? page.at(-1)?.[key] : null;
  return { page, next };
}

/** Supply the native relative-path shape on mixed installations only. */
export function legacyGrant(
  launch: {
    id: string;
    ags_enabled?: boolean;
    ags_lineitem?: string;
    nrps_enabled?: boolean;
    registration_scopes?: string[];
  },
  offered: string[],
  rosterScope: string,
) {
  const allows = (scope: string) => !launch.registration_scopes ||
    launch.registration_scopes.includes(scope);
  const scope = offered.filter(allows);
  const lineitems = `/ags/${launch.id}/lineitems`;
  return {
    roster: launch.nrps_enabled === true && allows(rosterScope),
    ags: launch.ags_enabled && scope.length
      ? {
        scope,
        lineitems,
        lineitem: launch.ags_lineitem
          ? `${lineitems}/${launch.ags_lineitem}`
          : undefined,
      }
      : undefined,
  };
}
