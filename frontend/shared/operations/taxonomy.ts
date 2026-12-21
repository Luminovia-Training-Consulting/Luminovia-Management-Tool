import { z } from "zod";
export const taxonomyColumns = [
  "label_de",
  "label_en",
  "kind",
  "aliases",
  "description_de",
  "description_en",
] as const;

/** Versioned catalogue entry with hierarchy, aliases and archive state. */
export interface TaxonomyTopic {
  id: string;
  label_de: string;
  label_en: string;
  kind: "topic" | "tool" | "language";
  parent_id: string | null;
  aliases: string[];
  description_de: string;
  description_en: string;
  archived_at: string | null;
  version: number;
  related_courses: { id: string; title: string }[];
}

/** Validate form input locally; the server independently enforces permissions, references and business-state constraints. */
export const taxonomyFormSchema = z.object({
  label_de: z.string().trim().min(1).max(120),
  label_en: z.string().trim().min(1).max(120),
  kind: z.enum(["topic", "tool", "language"]),
  parent_id: z.string(),
  aliases: z.string().max(2500),
  description_de: z.string().max(4000),
  description_en: z.string().max(4000),
});
/** Validated catalogue draft before alias normalization. */
export type TaxonomyFormValues = z.infer<typeof taxonomyFormSchema>;

/** Validate catalogue data, normalize unique aliases and reject forbidden controls. */
export function taxonomyPayload(values: TaxonomyFormValues) {
  const parsed = taxonomyFormSchema.parse(values);
  const controlText = (value: string) =>
    [...value].some(
      (character) =>
        character.charCodeAt(0) < 32 || character.charCodeAt(0) === 127,
    );
  const aliases = [
    ...new Map(
      parsed.aliases
        .split(",")
        .map((v) => v.trim())
        .filter(Boolean)
        .map((v) => [v.toLowerCase(), v]),
    ).values(),
  ];
  if (
    aliases.length > 20 ||
    aliases.some((value) => value.length > 120 || controlText(value))
  )
    throw new Error("invalid-aliases");
  if (controlText(parsed.label_de + parsed.label_en))
    throw new Error("invalid-labels");
  return { ...parsed, parent_id: parsed.parent_id || null, aliases };
}
