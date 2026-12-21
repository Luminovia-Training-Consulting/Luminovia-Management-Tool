/** Versioned installation-wide assignment customer visibility API. */
import { z } from "zod";

export const assignmentCustomerMode = z.enum([
  "scheduled",
  "on_confirmation",
  "management_only",
]);

export const assignmentCustomerSettingsSchema = z.strictObject({
  mode: assignmentCustomerMode,
  lead_hours: z.int().min(0).max(8760),
  revision: z.int().nonnegative(),
});

/** Companies can inherit the installation's default visibility without copying it. */
export const organisationAssignmentCustomerMode = z.enum([
  ...assignmentCustomerMode.options,
  "inherit",
]);
export const organisationAssignmentCustomerSettingsSchema =
  assignmentCustomerSettingsSchema.extend({
    mode: organisationAssignmentCustomerMode,
  });
