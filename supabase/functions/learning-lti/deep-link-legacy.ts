import { bounded } from "./tool-jwt.ts";

import type { Item, LineItem } from "./deep-link.ts";

function declaredGrading(value: unknown): LineItem | undefined {
  if (value === undefined) return undefined;
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error("line_item");
  }
  const { label, scoreMaximum, resourceId, tag, gradesReleased } =
    value as Record<string, unknown>;
  if (
    typeof scoreMaximum !== "number" || !Number.isFinite(scoreMaximum) ||
    scoreMaximum < 0.000001 || scoreMaximum > 1_000_000_000_000 ||
    (label !== undefined && (!bounded(label, 300) || !label.trim())) ||
    (resourceId !== undefined &&
      (!bounded(resourceId, 500) || !resourceId.trim())) ||
    (tag !== undefined && (!bounded(tag, 500) || !tag.trim())) ||
    (gradesReleased !== undefined && typeof gradesReleased !== "boolean")
  ) throw new Error("line_item");
  return { label, scoreMaximum, resourceId, tag, gradesReleased };
}

/** Legacy edge-side projection of one reviewed LTI Resource Link. */
export function selectedItem(input: unknown): Item | null {
  if (!Array.isArray(input) || input.length > 1) {
    throw new Error("selection_count");
  }
  if (input.length === 0) return null;
  const item = input[0];
  if (
    !item || typeof item !== "object" || item.type !== "ltiResourceLink" ||
    !bounded(item.title, 160) || !bounded(item.url, 1500)
  ) throw new Error("selection_shape");
  const destination = new URL(item.url);
  if (
    destination.protocol !== "https:" || destination.username ||
    destination.password ||
    destination.hash || /[\s\\]/.test(item.url)
  ) throw new Error("selection_destination");
  const custom = item.custom === undefined ? {} : item.custom;
  if (
    !custom || typeof custom !== "object" || Array.isArray(custom) ||
    JSON.stringify(custom).length > 4096 ||
    Object.entries(custom).some(([key, value]) =>
      !/^[A-Za-z0-9_]{1,80}$/.test(key) ||
      (value !== "" && !bounded(value, 512))
    )
  ) throw new Error("selection_parameters");
  const lineItem = declaredGrading(item.lineItem);
  return {
    title: item.title,
    url: item.url,
    custom,
    ...(lineItem ? { lineItem } : {}),
  };
}

export function responseSelection(input: Record<string, unknown>) {
  const { registration, deployment, message, version, data, items } = input;
  if (
    message !== "LtiDeepLinkingResponse" || version !== "1.3.0" ||
    typeof registration !== "string" || !registration || registration !== deployment ||
    typeof data !== "string" || !/^[0-9a-f]{64}$/.test(data)
  ) return { authorized: false } as const;
  return { authorized: true, data, item: selectedItem(items) } as const;
}

export function selectionSettings(gradeServiceEnabled: boolean) {
  return {
    accept_types: ["ltiResourceLink"],
    accept_presentation_document_targets: ["window"],
    accept_multiple: false,
    accept_lineitem: gradeServiceEnabled,
    auto_create: false,
  };
}
