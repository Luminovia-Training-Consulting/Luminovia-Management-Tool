/** Persist explicit defaults and nullable session changes, with separate venue and meeting facts. */
import { z } from 'zod'
import { instant, nonNegativeInt, positiveInt, uuid } from '../wire/zod-primitives.ts'

export const venueFields = [
  'name',
  'street',
  'house_number',
  'address_line',
  'postal_code',
  'city',
  'region',
  'country',
  'building',
  'floor',
  'room',
  'time_zone',
  'contact_name',
  'contact_phone',
  'contact_email',
  'reception',
  'access',
  'parking',
  'transport',
  'accessibility',
  'equipment',
  'notes',
] as const
export type VenueField = (typeof venueFields)[number]
export const venueDetails = z.partialRecord(z.enum(venueFields), z.string().max(1000))
export const venueSchema = z.object({
  id: uuid,
  revision: positiveInt,
  details: venueDetails,
  is_default: z.boolean(),
  archived_at: instant.nullable(),
})
export type Venue = z.infer<typeof venueSchema>
export const deliveryModes = ['online', 'onsite', 'hybrid'] as const
export const deliveryMode = z.enum(deliveryModes)
export const reportingMode = z.enum(['online', 'onsite', 'hybrid', 'mixed'])
export const meetingPlatforms = ['teams', 'zoom', 'meet', 'webex', 'other', 'company'] as const

export const deliveryModeLabels = { online: 'Online', onsite: 'Vor Ort', hybrid: 'Hybrid' } as const
export const deliveryPlatformLabels = {
  teams: 'Microsoft Teams',
  zoom: 'Zoom',
  meet: 'Google Meet',
  webex: 'Webex',
  other: 'Andere Plattform',
} as const

export const deliveryTextField = z
  .string()
  .max(2000)
  .refine((value) => !value.includes('\0'))

export const deliveryConfig = z.object({
  mode: deliveryMode.optional(),
  venue_id: uuid.nullish(),
  venue: venueDetails.nullish(),
  meeting_platform: z.enum(meetingPlatforms).nullish(),
  meeting_url: z.string().nullish(),
  meeting_id: z.string().nullish(),
  meeting_access: z.string().nullish(),
  teaching_instructions: z.string().nullish(),
})
export type DeliveryConfig = z.infer<typeof deliveryConfig>

export const boundedDeliveryConfig = deliveryConfig.extend({
  meeting_url: deliveryTextField.nullish(),
  meeting_id: deliveryTextField.nullish(),
  meeting_access: deliveryTextField.nullish(),
  teaching_instructions: deliveryTextField.nullish(),
})
export type BoundedDeliveryConfig = z.infer<typeof boundedDeliveryConfig>

export const deliveryView = z.object({
  organisation_id: uuid.nullable(),
  revision: nonNegativeInt,
  mode: reportingMode,
  can_edit: z.boolean(),
  overrides_enabled: z.boolean(),
  defaults: deliveryConfig.nullable(),
  sessions: z.array(
    z.object({
      id: uuid,
      starts_at: instant,
      ends_at: instant,
      effective: deliveryConfig.nullable(),
      override: deliveryConfig.nullable(),
    }),
  ),
})

export const boundedDeliveryView = deliveryView.omit({ mode: true }).extend({
  can_admin_override: z.boolean().optional(),
  defaults: boundedDeliveryConfig.nullable(),
  sessions: z.array(
    z.object({
      id: uuid,
      starts_at: instant,
      ends_at: instant,
      effective: boundedDeliveryConfig.nullable(),
      override: boundedDeliveryConfig.nullable(),
    }),
  ),
})
export type BoundedDeliveryView = z.infer<typeof boundedDeliveryView>

export const offerDelivery = z.object({
  mode: reportingMode,
  locations: z.array(z.object({ city: z.string().nullable(), country: z.string().nullable() })),
})
