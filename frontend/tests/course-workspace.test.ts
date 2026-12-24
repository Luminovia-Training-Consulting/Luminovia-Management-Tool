import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, expect, it, vi } from 'vitest'
import { readCourseResource } from '../app/lib/document-download'
import {
  changeMaterial,
  changeClassroom,
  validClassroomUrl,
  downloadMaterial,
  downloadable,
  mayShare,
  parseWorkspace,
  readWorkspace,
  reviewedVersions,
  shareMaterial,
  uploadMaterial,
} from '../app/lib/course-workspace'

const actor = '53efe02c-35e5-4db4-bfa7-72b168d53a52'
const run = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const id = 'eafc64db-de0d-44cc-af22-1318245cf84d'
const version = 'eafc64db-de0d-44cc-af22-1318245cf84e'
const resource = {
  id,
  name: 'Lehrplan.pdf',
  audience: 'staff',
  category: 'material',
  version: 1,
  version_id: version,
  sha256: 'f'.repeat(64),
  ownership_kind: 'staff',
  can_remove: true,
  acknowledged: false,
}
const access = {
  teacher: false,
  manager: true,
  client: false,
  learner: false,
  staff: true,
  lms_enabled: false,
}
const raw = {
  id: run,
  lms_enabled: false,
  access,
  resources: [resource],
  meeting_link: { url: 'https://example.invalid/course' },
  preparation: [{ id, label: 'Test', done: false }],
}
const workspace = parseWorkspace(raw, run)
const teaching = parseWorkspace(
  {
    ...raw,
    lms_enabled: true,
    access: { ...access, lms_enabled: true },
    meeting_link: { url: null, version: 2, can_edit: true },
    preparation: [{ id, label: 'Test', done: false, version: 3, client_visible: false }],
    settings_version: 8,
    contact_options: [{ id: version, name: 'Ansprechperson' }],
  },
  run,
)
const config = { supabaseUrl: 'https://example.invalid/backend', supabasePublishableKey: 'local' }
function fixture() {
  const session = { access_token: 'local-fixture', user: { id: actor } } as Session
  const getSession = vi.fn().mockResolvedValue({ data: { session } })
  const abortSignal = vi.fn().mockResolvedValue({ data: { id } })
  const setHeader = vi.fn().mockReturnThis()
  const rpc = vi.fn(() => ({ setHeader, abortSignal }))
  const client = { auth: { getSession }, rpc } as unknown as SupabaseClient
  const ctx = { run, client, session, config, signal: new AbortController().signal }
  return { ctx, rpc, getSession, abortSignal }
}
afterEach(() => {
  vi.unstubAllGlobals()
})

it('retains the invitation query and fragment, rejects malformed or unsafe links and pins the LMS version', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  const url = 'https://example.invalid:443/room?access=123#join'
  expect(validClassroomUrl(url)).toBe(true)
  for (const unsafe of [
    'http://example.invalid',
    'https://user@example.invalid',
    'https://local',
    'https://example..invalid',
    'https://example.invalid:99999',
    'https://example.invalid/ x',
    'https://example.invalid/\\path',
  ]) {
    await expect(
      changeClassroom(ctx, teaching, { kind: 'meeting', url: unsafe, company: false }),
    ).rejects.toThrow('invalid_url')
  }
  expect(rpc).not.toHaveBeenCalled()
  abortSignal
    .mockResolvedValueOnce({ data: { url, company_platform: false, can_edit: true, version: 3 } })
    .mockResolvedValueOnce({ data: { url: null, company_platform: true, can_edit: true, version: 3 } })
  await changeClassroom(ctx, teaching, { kind: 'meeting', url, company: false })
  expect(rpc).toHaveBeenLastCalledWith('set_course_meeting_link', {
    p_run_id: run,
    p_url: url,
    p_expected_version: 2,
  })
  await changeClassroom(ctx, teaching, { kind: 'meeting', url, company: true })
  expect(rpc).toHaveBeenLastCalledWith('set_course_company_platform', {
    p_run_id: run,
    p_expected_version: 2,
  })
})
it('guards checklist ownership, task and contact version tokens, and premium-only actions', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  await expect(
    changeClassroom(ctx, workspace, { kind: 'task', label: 'Test', visible: false }),
  ).rejects.toThrow('denied')
  await expect(changeClassroom(ctx, teaching, { kind: 'toggle', id: actor })).rejects.toThrow('denied')
  await expect(changeClassroom(ctx, teaching, { kind: 'contact', id: actor })).rejects.toThrow('denied')
  await expect(changeClassroom(ctx, teaching, { kind: 'attendance', id })).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  abortSignal
    .mockResolvedValueOnce({ data: { id, saved: true } })
    .mockResolvedValueOnce({ data: { id: version, saved: true } })
  await changeClassroom(ctx, teaching, { kind: 'toggle', id })
  expect(rpc).toHaveBeenLastCalledWith('course_workspace_action', {
    p_run_id: run,
    p_action: 'preparation_toggle',
    p_expected_version: 3,
    p_payload: { id, done: true },
  })
  await changeClassroom(ctx, teaching, { kind: 'contact', id: version })
  expect(rpc).toHaveBeenLastCalledWith('course_workspace_action', {
    p_run_id: run,
    p_action: 'contact_select',
    p_expected_version: 8,
    p_payload: { contact_id: version },
  })
})
it('only checks in the current learner during an explicit server-authorized session', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  const session = {
    id,
    starts_at: '2030-01-01T10:00:00Z',
    ends_at: '2030-01-01T11:00:00Z',
    attendance: null,
    can_check_in: true,
  }
  const learner = {
    ...raw,
    lms_enabled: true,
    access: { ...access, lms_enabled: true, learner: true, manager: false, staff: false },
    sessions: [session],
  }
  const room = parseWorkspace(learner, run)
  await expect(changeClassroom(ctx, room, { kind: 'task', label: 'Test', visible: false })).rejects.toThrow(
    'denied',
  )
  await expect(
    changeClassroom(
      ctx,
      parseWorkspace({ ...learner, sessions: [{ ...session, can_check_in: false }] }, run),
      { kind: 'attendance', id },
    ),
  ).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  abortSignal.mockResolvedValueOnce({ data: { saved: true, id: null } })
  await changeClassroom(ctx, room, { kind: 'attendance', id })
  expect(rpc).toHaveBeenLastCalledWith('course_workspace_action', {
    p_run_id: run,
    p_action: 'attendance_report',
    p_expected_version: 0,
    p_payload: { session_id: id },
  })
})
it('does not query the workspace if the internal installation is paused', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  abortSignal.mockResolvedValueOnce({ data: { edition: 'internal', lms_available: false } })
  expect(await readWorkspace(ctx)).toBeNull()
  expect(rpc).toHaveBeenCalledExactlyOnceWith('installation_capabilities', {})
})
it('reads standard materials with no premium-only fields, and rejects another run or conflicting access', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  abortSignal
    .mockResolvedValueOnce({ data: { edition: 'internal', lms_available: true } })
    .mockResolvedValueOnce({
      data: { ...raw, resources: [resource, { ...resource, id: actor, category: 'report' }] },
    })
  expect(await readWorkspace(ctx)).toEqual(workspace)
  expect(rpc).toHaveBeenLastCalledWith('course_workspace', { p_run_id: run, p_projection: 'browser_compact' })
  expect(workspace.resources).toHaveLength(1)
  expect(workspace.meeting).toBeUndefined()
  expect(workspace.preparation).toEqual([])
  expect(() => parseWorkspace(raw, actor)).toThrow('workspace_mismatch')
  expect(() => parseWorkspace({ ...raw, lms_enabled: true }, run)).toThrow('workspace_mismatch')
  const active = parseWorkspace({ ...raw, lms_enabled: true, access: { ...access, lms_enabled: true } }, run)
  expect(active.meeting).toBe(raw.meeting_link.url)
  expect(active.preparation).toEqual(raw.preparation)
})
it('loads reviewed versions only for current course managers and rejects stale or ambiguous options', async () => {
  const { ctx, rpc, abortSignal } = fixture()
  const option = { id: version, name: 'Inhalte.pdf', version: 2 }
  const data = { ...raw, share_options: [option] }
  const teacher = { ...access, manager: false, teacher: true }
  await expect(reviewedVersions(ctx, parseWorkspace({ ...raw, access: teacher }, run))).rejects.toThrow(
    'denied',
  )
  expect(rpc).not.toHaveBeenCalled()
  abortSignal
    .mockResolvedValueOnce({ data })
    .mockResolvedValueOnce({ data: { ...data, access: teacher } })
    .mockResolvedValueOnce({ data: { ...data, share_options: [option, option] } })
  expect(await reviewedVersions(ctx, workspace)).toEqual([option])
  expect(rpc).toHaveBeenLastCalledWith('course_workspace', { p_run_id: run, p_projection: 'browser' })
  await expect(reviewedVersions(ctx, workspace)).rejects.toThrow('denied')
  await expect(reviewedVersions(ctx, workspace)).rejects.toThrow('ambiguous_version')
})
it('never offers hidden, mismatched or unverified material for download', async () => {
  const { ctx } = fixture()
  const fetcher = vi.fn()
  vi.stubGlobal('fetch', fetcher)
  for (const row of [{ can_download: false }, { version_id: null }, { sha256: null }, { sha256: 'bad' }]) {
    const hidden = parseWorkspace({ ...raw, resources: [{ ...resource, ...row }] }, run)
    expect(downloadable(hidden.resources[0]!)).toBe(false)
    await expect(downloadMaterial(ctx, hidden, id)).rejects.toThrow('denied')
  }
  await expect(downloadMaterial(ctx, workspace, actor)).rejects.toThrow('denied')
  expect(fetcher).not.toHaveBeenCalled()
})
it('requires a clean personal material receipt, then shares that single version to the specified audience', async () => {
  const { ctx, rpc } = fixture()
  const file = new File(['sample'], 'Lehrplan.pdf', { type: 'application/pdf' })
  const doc = {
    id,
    owner_id: actor,
    scope: 'personal',
    kind: 'material',
    status: 'clean',
    current_version_id: version,
  }
  const fetcher = vi
    .fn()
    .mockResolvedValueOnce(Response.json({ document: { ...doc, owner_id: run } }))
    .mockResolvedValueOnce(Response.json({ document: doc }))
  vi.stubGlobal('fetch', fetcher)
  await expect(uploadMaterial(ctx, workspace, file, id)).rejects.toThrow()
  const clean = await uploadMaterial(ctx, workspace, file, id)
  expect(clean).toBe(version)
  const form = fetcher.mock.calls[1]?.[1].body as FormData
  expect(form.get('scope')).toBe('personal')
  expect(form.get('kind')).toBe('material')
  expect(form.get('client_id')).toBe(id)
  expect(form.has('owner_id')).toBe(false)
  expect(rpc).not.toHaveBeenCalled()
  await shareMaterial(ctx, workspace, clean, 'staff', 'material')
  expect(rpc).toHaveBeenCalledWith('course_workspace_action', {
    p_run_id: run,
    p_action: 'resource_share',
    p_expected_version: 0,
    p_payload: { audience: 'staff', category: 'material', version_id: version },
  })
})
it('binds academy uploads and withdrawal to the selected run and refuses mismatched uploaders', async () => {
  const { ctx, rpc } = fixture()
  const installation = { edition: 'customer-managed' as const, academy: true, writable: true, lms: true }
  const room = parseWorkspace(raw, run, installation)
  const scoped = { ...ctx, installation }
  const file = new File(['example'], 'Material.pdf', { type: 'application/pdf' })
  const document = {
    id,
    owner_id: actor,
    uploaded_by: actor,
    scope: 'personal',
    kind: 'material',
    status: 'clean',
    current_version_id: version,
  }
  const fetcher = vi
    .fn()
    .mockResolvedValueOnce(Response.json({ document: { ...document, uploaded_by: run } }))
    .mockResolvedValueOnce(Response.json({ document }))
  vi.stubGlobal('fetch', fetcher)
  await expect(uploadMaterial(scoped, room, file, id)).rejects.toThrow()
  expect(await uploadMaterial(scoped, room, file, id)).toBe(version)
  const [url, options] = fetcher.mock.calls[1]!
  expect(String(url)).toContain('?mode=academy-material')
  expect(Array.from((options.body as FormData).keys()).sort()).toEqual([
    'academy_course_id',
    'client_id',
    'file',
  ])
  expect(options.body.get('academy_course_id')).toBe(run)
  await shareMaterial(scoped, room, version, 'all', 'material')
  expect(rpc).toHaveBeenLastCalledWith('academy_course_material_action', {
    p_run_id: run,
    p_action: 'resource_share',
    p_id: version,
    p_audience: 'all',
    p_category: 'material',
  })
  await changeMaterial(scoped, room, id, 'resource_remove')
  expect(rpc).toHaveBeenLastCalledWith('academy_course_material_action', {
    p_run_id: run,
    p_action: 'resource_remove',
    p_id: id,
  })
  await expect(
    uploadMaterial({ ...scoped, installation: { ...installation, writable: false } }, room, file, id),
  ).rejects.toThrow('denied')
  expect(fetcher).toHaveBeenCalledTimes(2)
})
it('rejects premium-only actions, unauthorised removal, cross-run mutations and switched sessions', async () => {
  const { ctx, rpc, getSession } = fixture()
  const restricted = parseWorkspace(
    {
      ...raw,
      access: { ...access, staff: false, manager: false, learner: true },
      resources: [{ ...resource, can_remove: false }],
    },
    run,
  )
  expect(mayShare(restricted)).toBe(false)
  await expect(shareMaterial(ctx, restricted, version, 'all', 'material')).rejects.toThrow('denied')
  await expect(shareMaterial(ctx, workspace, version, 'staff', 'report')).rejects.toThrow('denied')
  await expect(changeMaterial(ctx, workspace, id, 'resource_acknowledge')).rejects.toThrow('denied')
  await expect(changeMaterial(ctx, restricted, id, 'resource_remove')).rejects.toThrow('denied')
  await expect(changeMaterial({ ...ctx, run: actor }, workspace, id, 'resource_remove')).rejects.toThrow(
    'denied',
  )
  getSession.mockResolvedValue({ data: { session: null } })
  await expect(changeMaterial(ctx, workspace, id, 'resource_remove')).rejects.toThrow()
  expect(rpc).not.toHaveBeenCalled()
  getSession.mockResolvedValue({ data: { session: ctx.session } })
  await changeMaterial(ctx, workspace, id, 'resource_remove')
  expect(rpc).toHaveBeenCalledWith('course_workspace_action', {
    p_run_id: run,
    p_action: 'resource_remove',
    p_payload: { id },
    p_expected_version: 0,
  })
})
it('requests only the resource ID, verifies SHA-256 and rechecks session before releasing export bytes', async () => {
  const { ctx, getSession } = fixture()
  const fetcher = vi.fn().mockImplementation(() => Promise.resolve(new Response('abc')))
  vi.stubGlobal('fetch', fetcher)
  const options = {
    ...ctx,
    resourceId: id,
    name: 'Test.pdf',
    sha256: 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
  }
  const blob = await readCourseResource(options)
  expect(await blob.text()).toBe('abc')
  expect(String(fetcher.mock.calls[0]?.[0])).toBe(
    'https://example.invalid/backend/functions/v1/course-documents',
  )
  expect(JSON.parse(fetcher.mock.calls[0]?.[1].body)).toEqual({ kind: 'resource', id })
  await expect(readCourseResource({ ...options, sha256: 'f'.repeat(64) })).rejects.toThrow(
    'DOCUMENT_MISMATCH',
  )
  getSession
    .mockResolvedValueOnce({ data: { session: ctx.session } })
    .mockResolvedValueOnce({ data: { session: null } })
  await expect(readCourseResource(options)).rejects.toThrow('DOCUMENT_SESSION_CHANGED')
})
