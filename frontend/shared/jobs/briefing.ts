import { z } from "zod";
/** Parse an external HTTP(S) destination without credentials or ambiguous control/space characters. */
export function briefingWebUrl(value: string): string | null {
  const text = value.trim();
  if (
    !text ||
    /\s/u.test(text) ||
    [...text].some((c) => c.charCodeAt(0) < 32 || c.charCodeAt(0) === 127)
  )
    return null;
  // Require the authored authority itself to be well-formed: URL() otherwise
  // repairs triple slashes, backslashes, empty ports and encoded host spellings.
  const authority = /^https?:\/\/([^/?#]+)(?:[/?#]|$)/iu.exec(text)?.[1];
  if (
    !authority ||
    text.includes("\\") ||
    !/^(?:[\p{L}\p{N}](?:[\p{L}\p{N}.-]*[\p{L}\p{N}])?|\[[a-f0-9:]+\])(?::[0-9]{1,5})?$/iu.test(
      authority,
    )
  )
    return null;
  const port = /:([0-9]+)$/.exec(authority)?.[1];
  if (port && (Number(port) < 1 || Number(port) > 65535)) return null;
  try {
    const url = new URL(text);
    return ["http:", "https:"].includes(url.protocol) &&
      url.hostname &&
      !url.username &&
      !url.password
      ? url.href
      : null;
  } catch {
    return null;
  }
}

/** PostgreSQL length(text) counts Unicode code points; Zod/HTML normally count
 * UTF-16 units. Bound both memory and the actual database character contract. */
function briefingText(limit: number) {
  return z
    .string()
    .trim()
    .max(limit * 2)
    .refine((value) => [...value].length <= limit);
}

/** Validate authored optional fields locally; PostgreSQL independently validates the closed payload. */
export const briefingValuesSchema = z
  .object({
    reference_url: briefingText(2048).refine(
      (value) => value === "" || briefingWebUrl(value) !== null,
    ),
    reference_label: briefingText(120),
    reference_description: briefingText(4000),
    contact_name: briefingText(120),
    contact_email: briefingText(254).refine(
      (value) => value === "" || /^[^\s@]+@[^\s@]+\.[^\s@]+$/u.test(value),
    ),
    contact_phone: briefingText(50).refine(
      (value) =>
        ![...value].some(
          (c) => c.charCodeAt(0) < 32 || c.charCodeAt(0) === 127,
        ),
    ),
    contact_description: briefingText(2000),
    contact_visibility: z.enum(["after_claim", "offer_viewers"]),
  })
  .strict();
/** Editable values exclude all server capability, visibility and version fields. */
export type BriefingValues = z.infer<typeof briefingValuesSchema>;

/** Server projection contains redacted strings when contact visibility is not currently granted. */
export interface JobBriefingData extends BriefingValues {
  fallback_contact?: { name: string; email: string; phone: string } | null;
  version: number;
  has_contact: boolean;
  contact_visible: boolean;
  can_manage: boolean;
  can_edit: boolean;
}

export const responseSchema = briefingValuesSchema.extend({
  // PostgreSQL validates stored links, but its authority parser is not the
  // browser's complete WHATWG/IDNA implementation. Keep a bounded raw value
  // readable/editable if those parsers ever differ; rendering separately uses
  // briefingWebUrl, so an unparseable destination can never become a link.
  reference_url: briefingText(2048),
  version: z.number().int().nonnegative(),
  fallback_contact: z
    .object({ name: z.string(), email: z.string(), phone: z.string() })
    .nullable()
    .optional(),
  has_contact: z.boolean(),
  contact_visible: z.boolean(),
  can_manage: z.boolean(),
  can_edit: z.boolean(),
});

/** Select only writable fields; view capabilities and response metadata never enter a mutation. */
export function briefingValues(data: BriefingValues): BriefingValues {
  return {
    reference_url: data.reference_url,
    reference_label: data.reference_label,
    reference_description: data.reference_description,
    contact_name: data.contact_name,
    contact_email: data.contact_email,
    contact_phone: data.contact_phone,
    contact_description: data.contact_description,
    contact_visibility: data.contact_visibility,
  };
}
