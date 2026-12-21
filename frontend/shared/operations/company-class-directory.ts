import {z} from "zod";
/** Reserved roster filter value, never a class identifier sent to the server. */
export const unassignedClassFilter = "unassigned";

export const companyClassDirectorySchema = z.object({
  classes: z.array(
    z.object({
      id: z.uuid(),
      name: z.string(),
      meeting_url: z.string().nullable(),
    }),
  ),
  contact_id: z.uuid().nullable(),
  contact_source: z
    .enum(["company_default", "company_single", "none"])
    .nullable()
    .optional(),
  contacts: z.array(
    z.object({
      id: z.uuid(),
      name: z.string(),
      email: z.string().nullable(),
      phone: z.string().nullable(),
    }),
  ),
});
