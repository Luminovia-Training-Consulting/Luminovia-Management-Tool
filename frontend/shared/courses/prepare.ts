import { z } from 'zod'
import { courseJsonFailure } from './course-json-context'
import {
  cacheVerifiedCourseJsonBytes,
  copyVerifiedCourseJsonMaterialCache,
  courseJsonSha256,
  courseJsonPackageSchema,
  courseJsonImportPayloadSchema,
  decodeCourseJsonBytes,
  getVerifiedCourseJsonBytes,
  isCourseJsonPdfMaterial,
  type CourseJsonMaterial,
  type CourseJsonPackage,
} from './course-json-package'

/** Preserve the original retry key for the first copy and use the file's position for subsequent copies. */
export async function uploadIdentity(
  requestId: string,
  file: CourseJsonMaterial,
  duplicatePosition?: number,
) {
  const identity = [
    duplicatePosition === undefined ? 'course-json-material-v1' : 'course-json-material-v2',
    requestId.toLowerCase(),
    file.audience,
    file.name.normalize('NFC').trim(),
    file.mime_type,
    file.sha256,
  ]
  if (duplicatePosition !== undefined) identity.push(String(duplicatePosition))
  const bytes = new TextEncoder().encode(identity.join('\0'))
  const digest = await courseJsonSha256(bytes)
  const variant = ((parseInt(digest.charAt(16), 16) & 3) | 8).toString(16)
  return `${digest.slice(0, 8)}-${digest.slice(8, 12)}-8${digest.slice(13, 16)}-${variant}${digest.slice(17, 20)}-${digest.slice(20, 32)}`
}

type Review = {
  packageData: CourseJsonPackage
  organisationId: string | null
  requestId: string
  publish: boolean
  assign: boolean
  existingJobId?: string
  createCopy?: boolean
  assignee?: { id: string; display_name: string } | null
  synthesizeOffer?: boolean
  templateOnly?: boolean
  audienceOverride?: 'company' | 'marketplace'
  requiresContractOverride?: boolean
  signal?: AbortSignal
}

const lecturerOverrideSchema = z.strictObject({
  id: z.uuid(),
  display_name: z.string().trim().min(1).max(200),
})

/** Validate every file before the first write. Both UIs bind the same request
 * and attachment identifiers to the same reviewed command. */
export async function prepareCourseJsonImport(
  {
    packageData,
    organisationId,
    requestId,
    publish,
    assign,
    existingJobId,
    createCopy,
    assignee,
    synthesizeOffer,
    templateOnly,
    audienceOverride,
    requiresContractOverride,
    signal,
  }: Review,
  prepareCourseJsonMaterial: (item: CourseJsonMaterial, clientId: string) => Promise<string>,
) {
  const requestKey = z.uuid().parse(requestId)
  const target = z.uuid().nullable().parse(organisationId)
  const chosenAssignee = assignee ? lecturerOverrideSchema.parse(assignee) : null
  const normalizedInput = templateOnly
    ? { ...packageData, run: null, offer: null, materials: [] }
    : packageData
  const sourceMaterials = normalizedInput.materials
  const { materials: embedded = [], ...json } = courseJsonPackageSchema.parse(normalizedInput)
  copyVerifiedCourseJsonMaterialCache(sourceMaterials, embedded)
  const uploadable = embedded.filter((material) => !isCourseJsonPdfMaterial(material))
  if (!json.offer && synthesizeOffer) {
    if (!publish || !json.run) throw new Error('course_json_offer_required')
    if (!target) throw new Error('course_json_batch_destination')
    json.offer = {
      linked_course: true,
      title: json.course.title.trim().slice(0, 200),
      audience: 'company',
      publication: 'published',
      terms: 'Accepted lecturer assignment terms.',
    }
  }
  if (json.offer && !templateOnly) {
    if (audienceOverride === 'company') {
      if (!json.offer.linked_course) throw new Error('course_json_audience_invalid')
      const rest = { ...json.offer }
      delete rest.pricing
      delete rest.training_components
      json.offer = {
        ...rest,
        audience: 'company',
        requires_contract: false,
        terms: rest.terms?.trim() ? rest.terms : 'Accepted lecturer assignment terms.',
      }
    } else if (audienceOverride === 'marketplace') {
      if (!json.offer.pricing) throw new Error('course_json_offer_required')
      json.offer = {
        ...json.offer,
        audience: 'marketplace',
        requires_contract: requiresContractOverride ?? json.offer.requires_contract ?? false,
        terms: json.offer.terms?.trim() ? json.offer.terms : 'Accepted lecturer assignment terms.',
      }
    } else if (requiresContractOverride !== undefined && json.offer.audience === 'marketplace') {
      json.offer = {
        ...json.offer,
        requires_contract: requiresContractOverride,
      }
    }
  }
  if (assign && chosenAssignee && json.offer) {
    json.offer = {
      ...json.offer,
      assignee: {
        display_name: chosenAssignee.display_name,
        account_id: chosenAssignee.id.toLowerCase(),
      },
    }
  }
  if (
    existingJobId !== undefined &&
    (createCopy ||
      !assign ||
      !publish ||
      !json.offer?.internal_customer_price ||
      !z.uuid().safeParse(existingJobId).success)
  )
    throw new Error('course_json_existing_match')
  // Check all unverified declared bytes before preparing any private uploads.
  for (const [index, file] of uploadable.entries()) {
    signal?.throwIfAborted()
    if (getVerifiedCourseJsonBytes(file)) continue
    const bytes = decodeCourseJsonBytes(file)
    if ((await courseJsonSha256(bytes)) !== file.sha256)
      courseJsonFailure(new Error('course_json_material_changed'), {
        material: index + 1,
      })
    cacheVerifiedCourseJsonBytes(file, bytes)
  }
  if (publish && !json.offer) throw new Error('course_json_offer_required')
  if (assign && (!publish || !json.offer?.assignee))
    throw new Error('course_json_assignment_requires_publication')
  if (json.offer && !assign) delete json.offer.assignee
  const planned: {
    index: number
    item: CourseJsonMaterial
    clientId: string
  }[] = []
  const staged = new Set<string>()
  for (const [index, item] of uploadable.entries()) {
    const firstIdentity = await uploadIdentity(requestKey, item)
    const clientId = staged.has(firstIdentity)
      ? await uploadIdentity(requestKey, item, index + 1)
      : firstIdentity
    staged.add(firstIdentity)
    planned.push({ index, item, clientId })
  }
  const materials: NonNullable<z.input<typeof courseJsonImportPayloadSchema>['materials']> = new Array(
    planned.length,
  )
  const failures: { index: number; error: unknown }[] = []
  let next = 0
  const workers = Math.min(2, planned.length)
  await Promise.all(
    Array.from({ length: workers }, async () => {
      while (!failures.length && next < planned.length) {
        const current = planned[next++]
        if (!current) break
        try {
          signal?.throwIfAborted()
          const version_id = await prepareCourseJsonMaterial(current.item, current.clientId).catch((error) =>
            courseJsonFailure(error, { material: current.index + 1 }),
          )
          materials[current.index] = {
            version_id,
            sha256: current.item.sha256,
            audience: current.item.audience,
            category: current.item.category,
          }
        } catch (error) {
          failures.push({ index: current.index, error })
          break
        }
      }
    }),
  )
  if (failures.length) {
    failures.sort((a, b) => a.index - b.index)
    throw failures[0]!.error
  }
  return {
    p_request_id: requestKey,
    p_organisation_id: target,
    p_payload: courseJsonImportPayloadSchema.parse({
      ...json,
      materials,
      ...(existingJobId ? { offer: { ...json.offer, existing_job_id: existingJobId } } : {}),
    }),
    p_publish: publish,
  }
}
