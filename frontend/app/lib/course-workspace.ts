import { z } from 'zod'
import type { TemplateContext } from './template-library'
import type { Installation } from './installation'
import { assertCurrent } from './portal-setup'
import { downloadCourseResource } from './document-download'
import { uploadDocument } from './document-upload'
import { quizSchema } from './course-quiz'

const uuid = z.uuid()
const audience = z.enum(['staff', 'client', 'participants', 'all'])
export type Audience = z.infer<typeof audience>
export const audienceLabels: Record<Audience, string> = {
  staff: 'Lehrkräfte und Team',
  client: 'Firma',
  participants: 'Teilnehmende',
  all: 'Alle im Kurs',
}
const resource = z.object({
  id: uuid,
  name: z.string(),
  version_id: uuid.nullable(),
  version: z.int().positive(),
  sha256: z.string().nullable(),
  audience,
  category: z.enum(['material', 'report']),
  can_remove: z.boolean(),
  can_download: z.boolean().optional(),
  acknowledged: z.boolean(),
  ownership_kind: z.enum(['company', 'staff', 'lecturer']),
})
const schema = z.object({
  id: uuid,
  title: z.string().optional(),
  description: z.string().nullish(),
  syllabus: z.string().nullish(),
  ended: z.boolean().nullish(),
  notebook: z.object({ body: z.string(), version: z.int().nonnegative() }).nullish(),
  feedback: z
    .object({ rating: z.int().min(1).max(5), comment: z.string(), version: z.int().nonnegative() })
    .nullish(),
  feedback_summary: z
    .object({
      count: z.int().nonnegative(),
      average: z.number().nullable(),
      comments: z.string().array().nullable(),
    })
    .nullish(),
  completion: z.object({ id: uuid, created_at: z.iso.datetime({ offset: true }) }).nullish(),
  quiz: quizSchema.nullish(),
  roster: z.array(z.object({ user_id: uuid, name: z.string(), status: z.string() })).optional(),
  exams: z
    .object({
      required: z.boolean(),
      documents: z.array(
        z.object({ id: uuid, name: z.string(), version_id: uuid, version: z.int().positive() }),
      ),
    })
    .nullish(),
  time_zone: z.string().optional(),
  lms_enabled: z.boolean(),
  access: z.object({
    lms_enabled: z.boolean(),
    manager: z.boolean(),
    teacher: z.boolean(),
    staff: z.boolean(),
    client: z.boolean(),
    learner: z.boolean(),
  }),
  resources: z.array(resource),
  meeting_link: z
    .object({
      url: z.string().nullable(),
      version: z.int().nonnegative().optional(),
      can_edit: z.boolean().optional(),
      company_platform: z.boolean().optional(),
    })
    .nullish(),
  preparation: z
    .array(
      z.object({
        id: uuid,
        label: z.string(),
        done: z.boolean(),
        version: z.int().nonnegative().optional(),
        client_visible: z.boolean().optional(),
      }),
    )
    .optional(),
  sessions: z
    .array(
      z.object({
        id: uuid,
        starts_at: z.iso.datetime({ offset: true }),
        ends_at: z.iso.datetime({ offset: true }),
        can_check_in: z.boolean(),
        attendance: z.string().nullish(),
        personal_register_status: z.string().nullish(),
      }),
    )
    .optional(),
  contact: z.object({ name: z.string(), email: z.string().nullish(), phone: z.string().nullish() }).nullish(),
  contact_options: z.array(z.object({ id: uuid, name: z.string() })).optional(),
  selected_contact_id: uuid.nullish(),
  settings_version: z.int().nonnegative().optional(),
  training_block_job_id: uuid.nullish(),
})
export type CourseResource = z.infer<typeof resource>
export type CourseWorkspace = ReturnType<typeof parseWorkspace>
export type WorkspaceContext = TemplateContext & {
  run: string
  installation?: Installation
  config: { supabaseUrl: string; supabasePublishableKey: string }
}
export function parseWorkspace(data: unknown, run: string, installation?: Installation) {
  const result = schema.parse(data)
  if (
    result.id !== run ||
    (result.lms_enabled && installation?.lms === false) ||
    result.access.lms_enabled !== result.lms_enabled ||
    [result.resources, result.preparation, result.sessions, result.contact_options].some(
      (rows) => rows && new Set(rows.map((row) => row.id)).size !== rows.length,
    )
  )
    throw new Error('workspace_mismatch')
  return {
    id: run,
    academy: installation?.academy === true,
    writable: installation?.writable !== false,
    roster: result.lms_enabled && (result.access.staff || result.access.client) ? result.roster : undefined,
    title: result.title,
    description: result.description,
    syllabus: result.syllabus,
    notebook: result.lms_enabled ? result.notebook : null,
    feedback:
      result.lms_enabled && result.ended && (result.access.learner || result.access.client)
        ? result.feedback
        : undefined,
    summary:
      result.lms_enabled &&
      (result.access.staff || result.access.client) &&
      result.feedback_summary &&
      result.feedback_summary.count >= 3
        ? result.feedback_summary
        : null,
    completion: result.lms_enabled && result.access.learner ? result.completion : null,
    quiz:
      result.lms_enabled && result.access.learner && !result.access.staff && result.quiz?.published
        ? result.quiz
        : null,
    exams: result.lms_enabled ? result.exams : null,
    zone: result.time_zone,
    registerSessions:
      result.lms_enabled && (result.access.manager || result.access.teacher || result.access.client)
        ? (result.sessions ?? [])
        : [],
    lms: result.lms_enabled,
    access: result.access,
    resources: result.resources.filter((row) => result.lms_enabled || row.category === 'material'),
    meeting:
      result.lms_enabled &&
      result.meeting_link?.url &&
      !result.meeting_link.company_platform &&
      validClassroomUrl(result.meeting_link.url)
        ? result.meeting_link.url
        : undefined,
    link: result.lms_enabled ? result.meeting_link : null,
    sessions: result.lms_enabled && result.access.learner ? (result.sessions ?? []) : [],
    contact: result.contact,
    contacts:
      !installation?.academy && result.lms_enabled && result.access.manager
        ? (result.contact_options ?? [])
        : [],
    selectedContact: result.lms_enabled && result.access.manager ? result.selected_contact_id : null,
    settingsVersion: result.lms_enabled && result.access.manager ? result.settings_version : undefined,
    preparation: result.lms_enabled ? (result.preparation ?? []) : [],
    job: result.training_block_job_id,
  }
}
export function mayShare(workspace: CourseWorkspace) {
  if (!workspace.writable) return false
  const { manager, teacher, staff, client } = workspace.access
  if (workspace.academy) return manager || teacher || client
  return client || (staff && (manager || teacher))
}
export type ClassroomChange =
  | { kind: 'meeting'; url: string; company: boolean }
  | { kind: 'contact'; id: string }
  | { kind: 'task'; label: string; visible: boolean }
  | { kind: 'toggle'; id: string }
  | { kind: 'attendance'; id: string }
  | { kind: 'notebook'; body: string }
  | { kind: 'feedback'; rating: number; comment: string }
export function validClassroomUrl(url: string) {
  if (url.length > 2048 || /[^!-~]/.test(url) || url.includes('\\')) return false
  const parsed = /^https:\/\/([^:/?#]+)(?::([0-9]{1,5}))?(?:[/?#]|$)/.exec(url)
  const host = parsed?.[1]
  if (!host || host.length > 253 || !host.includes('.') || !/^[a-zA-Z]/.test(host.split('.').at(-1) ?? ''))
    return false
  if (parsed[2] && (Number(parsed[2]) < 1 || Number(parsed[2]) > 65535)) return false
  return host.split('.').every((part) => /^[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?$/.test(part))
}
export async function changeClassroom(ctx: WorkspaceContext, room: CourseWorkspace, change: ClassroomChange) {
  if (room.id !== ctx.run || !room.lms || !room.writable || ctx.installation?.writable === false)
    throw new Error('denied')
  const { access, link } = room
  if (change.kind === 'meeting') {
    if (room.academy || !link?.can_edit || link.version === undefined || !mayShare(room))
      throw new Error('denied')
    const url = change.company ? null : change.url.trim() || null
    if (url && !validClassroomUrl(url)) throw new Error('invalid_url')
    const args = { p_expected_version: link.version }
    const data = change.company
      ? await workspaceRpc(ctx, 'set_course_company_platform', args)
      : await workspaceRpc(ctx, 'set_course_meeting_link', { ...args, p_url: url })
    const saved = z
      .object({ url: z.string().nullable(), company_platform: z.boolean(), version: z.int().nonnegative() })
      .parse(data)
    const changed = url !== link.url || change.company !== !!link.company_platform
    if (
      saved.url !== url ||
      saved.company_platform !== change.company ||
      saved.version !== link.version + (changed ? 1 : 0)
    )
      throw new Error('unconfirmed')
    return
  }
  const action = async (
    name: string,
    payload: Record<string, string | boolean | number | null>,
    expected = 0,
  ) => {
    if (room.academy && ['contact_select', 'attendance_report'].includes(name)) throw new Error('denied')
    const response = await workspaceRpc(
      ctx,
      room.academy ? 'academy_learning_action' : 'course_workspace_action',
      {
        p_action: name,
        p_payload: payload,
        p_expected_version: expected,
      },
    )
    return z.object({ saved: z.literal(true), id: uuid.nullable() }).parse(response).id
  }
  if (change.kind === 'notebook') {
    if (!room.notebook) throw new Error('denied')
    if (
      (await action(
        'notebook',
        { body: z.string().max(12000).parse(change.body) },
        room.notebook.version,
      )) !== null
    )
      throw new Error('unconfirmed')
  } else if (change.kind === 'feedback') {
    if (room.feedback === undefined || !(access.learner || access.client)) throw new Error('denied')
    if (
      (await action(
        'feedback',
        {
          rating: z.int().min(1).max(5).parse(change.rating),
          comment: z.string().max(2000).parse(change.comment),
        },
        room.feedback?.version ?? 0,
      )) !== null
    )
      throw new Error('unconfirmed')
  } else if (change.kind === 'task') {
    if (!access.manager) throw new Error('denied')
    const id = await action('preparation_create', {
      ...(room.academy ? { request_id: crypto.randomUUID() } : {}),
      label: z.string().trim().min(1).max(300).parse(change.label),
      client_visible: change.visible,
    })
    if (!id) throw new Error('unconfirmed')
  } else if (change.kind === 'toggle') {
    const row = room.preparation.find((item) => item.id === change.id)
    if (!access.staff || row?.version === undefined) throw new Error('denied')
    if ((await action('preparation_toggle', { id: row.id, done: !row.done }, row.version)) !== row.id)
      throw new Error('unconfirmed')
  } else if (change.kind === 'contact') {
    const id = change.id || null
    if (
      !access.manager ||
      room.settingsVersion === undefined ||
      (id && !room.contacts.some((item) => item.id === id))
    )
      throw new Error('denied')
    if ((await action('contact_select', { contact_id: id }, room.settingsVersion)) !== id)
      throw new Error('unconfirmed')
  } else {
    const slot = room.sessions.find((item) => item.id === change.id)
    if (!access.learner || !slot?.can_check_in || slot.attendance) throw new Error('denied')
    if ((await action('attendance_report', { session_id: slot.id })) !== null) throw new Error('unconfirmed')
  }
}
export function downloadable(row: CourseResource) {
  return row.can_download !== false && !!row.version_id && !!row.sha256 && /^[a-f0-9]{64}$/.test(row.sha256)
}
type WorkspaceRpcName = Extract<
  import('./scoped-rpc').NativeRpcName,
  | 'course_workspace'
  | 'academy_learning_action'
  | 'academy_course_material_action'
  | 'course_workspace_action'
  | 'set_course_meeting_link'
  | 'set_course_company_platform'
>
type WorkspaceRpcArgs<K extends WorkspaceRpcName> = K extends 'academy_course_material_action'
  ? Omit<import('./scoped-rpc').NativeRpcArgs<K>, 'p_run_id' | 'p_audience' | 'p_category'> &
      Partial<Pick<import('./scoped-rpc').NativeRpcArgs<K>, 'p_audience' | 'p_category'>>
  : Omit<import('./scoped-rpc').NativeRpcArgs<K>, 'p_run_id'>
async function workspaceRpc<K extends WorkspaceRpcName>(
  ctx: WorkspaceContext,
  name: K,
  args: WorkspaceRpcArgs<K>,
) {
  const { client, session, signal } = ctx
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client
    .rpc(name, { p_run_id: uuid.parse(ctx.run), ...args })
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return data
}
async function request(
  ctx: WorkspaceContext,
  action?: {
    name: 'resource_share' | 'resource_remove' | 'resource_acknowledge'
    payload: Record<string, string>
  },
  projection: 'browser' | 'browser_compact' = 'browser_compact',
) {
  return action
    ? workspaceRpc(ctx, 'course_workspace_action', {
        p_expected_version: 0,
        p_action: action.name,
        p_payload: action.payload,
      })
    : workspaceRpc(ctx, 'course_workspace', { p_projection: projection })
}
export async function lmsAvailable(ctx: TemplateContext) {
  const { client, session, signal } = ctx
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client
    .rpc('installation_capabilities')
    .setHeader('Authorization', 'Bearer ' + session.access_token)
    .abortSignal(signal)
  signal.throwIfAborted()
  if (error) throw error
  const flags = z.object({ edition: z.string(), lms_available: z.boolean() }).parse(data)
  if (flags.edition !== 'internal') throw new Error('denied')
  return flags.lms_available
}
export async function readWorkspace(ctx: WorkspaceContext) {
  if (ctx.installation ? !ctx.installation.academy && !ctx.installation.lms : !(await lmsAvailable(ctx)))
    return null
  return parseWorkspace(await request(ctx), ctx.run, ctx.installation)
}
const option = z.object({ id: uuid, name: z.string(), version: z.int().positive() })
export type ReviewedVersion = z.infer<typeof option>
export async function reviewedVersions(ctx: WorkspaceContext, workspace: CourseWorkspace) {
  if (workspace.academy || ctx.run !== workspace.id || !workspace.access.manager || !mayShare(workspace))
    throw new Error('denied')
  const data = await request(ctx, undefined, 'browser')
  const fresh = parseWorkspace(data, ctx.run)
  if (!fresh.access.manager || !mayShare(fresh) || workspace.lms !== fresh.lms) throw new Error('denied')
  const { share_options } = z.object({ share_options: z.array(option) }).parse(data)
  if (new Set(share_options.map((row) => row.id)).size !== share_options.length)
    throw new Error('ambiguous_version')
  return share_options
}
function scopedRow(ctx: WorkspaceContext, workspace: CourseWorkspace, id: string) {
  const row = workspace.resources.find((item) => item.id === id)
  if (ctx.run !== workspace.id || !row) throw new Error('denied')
  return row
}
export async function downloadMaterial(ctx: WorkspaceContext, workspace: CourseWorkspace, id: string) {
  const row = scopedRow(ctx, workspace, id)
  if (!downloadable(row) || !row.sha256) throw new Error('denied')
  await downloadCourseResource({ ...ctx, name: row.name, resourceId: row.id, sha256: row.sha256 })
}
export async function changeMaterial(
  ctx: WorkspaceContext,
  workspace: CourseWorkspace,
  id: string,
  name: 'resource_remove' | 'resource_acknowledge',
) {
  const row = scopedRow(ctx, workspace, id)
  if (
    !workspace.writable ||
    ctx.installation?.writable === false ||
    (name === 'resource_remove'
      ? !row.can_remove || (workspace.academy && !mayShare(workspace))
      : !workspace.lms ||
        (!workspace.academy && !mayShare(workspace)) ||
        !downloadable(row) ||
        row.acknowledged)
  )
    throw new Error('denied')
  const response = workspace.academy
    ? name === 'resource_remove'
      ? await workspaceRpc(ctx, 'academy_course_material_action', { p_action: name, p_id: row.id })
      : await workspaceRpc(ctx, 'academy_learning_action', {
          p_action: name,
          p_payload: { id: row.id },
          p_expected_version: 0,
        })
    : await request(ctx, { name, payload: { id: row.id } })
  z.object({ id: z.literal(id) }).parse(response)
}
export async function uploadMaterial(
  ctx: WorkspaceContext,
  workspace: CourseWorkspace,
  file: File,
  key: string,
) {
  if (
    ctx.run !== workspace.id ||
    !mayShare(workspace) ||
    ctx.installation?.writable === false ||
    workspace.academy !== (ctx.installation?.academy === true)
  )
    throw new Error('denied')
  const uploaded = await uploadDocument(
    ctx.client,
    ctx.session,
    ctx.config,
    workspace.academy
      ? { scope: 'academy-material', kind: 'material', targetId: workspace.id }
      : { scope: 'personal', kind: 'material' },
    file,
    key,
    ctx.signal,
  )
  return uploaded.current_version_id
}
export async function shareMaterial(
  ctx: WorkspaceContext,
  workspace: CourseWorkspace,
  version: string,
  target: Audience,
  category: 'material' | 'report',
) {
  if (
    ctx.run !== workspace.id ||
    !mayShare(workspace) ||
    ctx.installation?.writable === false ||
    workspace.academy !== (ctx.installation?.academy === true) ||
    (!workspace.lms && category !== 'material')
  )
    throw new Error('denied')
  const response = workspace.academy
    ? await workspaceRpc(ctx, 'academy_course_material_action', {
        p_action: 'resource_share',
        p_id: uuid.parse(version),
        p_audience: audience.parse(target),
        p_category: z.enum(['material', 'report']).parse(category),
      })
    : await request(ctx, {
        name: 'resource_share',
        payload: {
          version_id: uuid.parse(version),
          audience: audience.parse(target),
          category: z.enum(['material', 'report']).parse(category),
        },
      })
  return z.object({ id: uuid }).parse(response).id
}
