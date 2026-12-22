import type { SupabaseClient } from '@supabase/supabase-js'

export type LtiAuthSession = {
  user: { id: string }
  access_token: string
} | null

export type LtiToolLink = {
  id: string
  title: string
}

export type LtiTool = {
  id: string
  title: string
  active: boolean
  version: number
  client_id?: string
  login_uri?: string
  redirect_uri?: string
  target_uri?: string
  nrps_enabled?: boolean
  ags_enabled?: boolean
  view_grades?: boolean
  tool_public_key?: JsonWebKey | null
  deep_link_uri?: string | null
  can_select: boolean
  can_withdraw: boolean
  links: LtiToolLink[]
}

export type LtiToolList = {
  can_manage: boolean
  can_launch: boolean
  tools: LtiTool[]
}

export type LtiToolDraft = {
  title: string
  client_id: string
  login_uri: string
  redirect_uri: string
  target_uri: string
  active: boolean
}

export type SaveLtiToolInput = LtiToolDraft & {
  id: string
  run_id: string
  expected_version: number
}

export type LtiSelection = {
  run_id: string
  title: string | null
  target_uri: string | null
  published: boolean
  line_item?: { label: string; maximum: number }
}

export type LtiLaunchStart = {
  redirect: string
  login_hint: string
}

export type LtiLaunchResult = {
  redirect: string
  state: string
  id_token: string
}

export const ltiPendingKey = 'luminovia-lti-pending'

export const ltiAuthorizeFields = [
  'scope',
  'response_type',
  'response_mode',
  'prompt',
  'client_id',
  'redirect_uri',
  'login_hint',
  'lti_message_hint',
  'nonce',
  'state',
] as const

export type LtiAuthorizeField = (typeof ltiAuthorizeFields)[number]
export type LtiAuthorizeFields = Record<LtiAuthorizeField, string>

const uuidPattern = /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i

export function isUuid(value: string): boolean {
  return uuidPattern.test(value)
}

export function isHttpsUrl(value: string): boolean {
  try {
    return new URL(value).protocol === 'https:'
  } catch {
    return false
  }
}

/** Local cache partition only. Authorization always comes from the server. */
export function ltiSessionBoundary(accessToken: string | undefined): string | null {
  try {
    const encoded = accessToken?.split('.')[1]
    if (!encoded) return null
    const base64 = encoded.replaceAll('-', '+').replaceAll('_', '/')
    const padded = base64.padEnd(base64.length + ((4 - (base64.length % 4)) % 4), '=')
    const claims = JSON.parse(atob(padded)) as {
      session_id?: unknown
      aal?: unknown
    }
    if (
      typeof claims.session_id === 'string' &&
      uuidPattern.test(claims.session_id) &&
      (claims.aal === 'aal1' || claims.aal === 'aal2')
    ) {
      return `${claims.session_id}:${claims.aal}`
    }
  } catch {
    // Session data from an older runtime may have no native cache boundary.
  }
  return null
}

/** Bind an LTI browser handoff to one validated actor and native Auth session. */
export function ltiSessionMatches(expected: LtiAuthSession, current: LtiAuthSession): boolean {
  const expectedBoundary = ltiSessionBoundary(expected?.access_token)
  const currentBoundary = ltiSessionBoundary(current?.access_token)
  return Boolean(
    expected &&
    current &&
    expectedBoundary &&
    currentBoundary &&
    expected.user.id === current.user.id &&
    expectedBoundary === currentBoundary,
  )
}

/** Run a one-time handoff action only after a fresh Auth lookup confirms its owner. */
export async function withLtiSession<T>(
  expected: LtiAuthSession,
  getCurrent: () => Promise<LtiAuthSession>,
  action: () => Promise<T>,
): Promise<T> {
  if (!ltiSessionMatches(expected, await getCurrent())) throw new Error('lti_session')
  return action()
}

export function parseLtiAuthorizeQuery(search: string): LtiAuthorizeFields {
  const query = new URLSearchParams(search)
  const fields: Partial<LtiAuthorizeFields> = {}
  for (const name of ltiAuthorizeFields) {
    const values = query.getAll(name)
    if (values.length !== 1 || !values[0]) throw new Error('lti_parameters')
    fields[name] = values[0]
  }
  return fields as LtiAuthorizeFields
}

function requireOnline(): void {
  if (typeof navigator !== 'undefined' && navigator.onLine === false) {
    throw new Error('offline')
  }
}

/** Read the current course projection. Teachers and learners never receive tool configuration. */
export async function loadCourseLtiTools(
  client: SupabaseClient,
  runId: string,
  signal?: AbortSignal,
): Promise<LtiToolList> {
  requireOnline()
  const args: import('./scoped-rpc').NativeRpcArgs<'course_lti_tools'> = { p_run_id: runId }
  const request = client.rpc('course_lti_tools' satisfies import('./scoped-rpc').NativeRpcName, args)
  const { data, error } = signal ? await request.abortSignal(signal) : await request
  if (error) throw error
  return data as LtiToolList
}

/** Save one deployment against the manager's reviewed revision. */
export async function saveCourseLtiTool(client: SupabaseClient, input: SaveLtiToolInput): Promise<void> {
  requireOnline()
  const args: import('./scoped-rpc').NativeRpcArgs<'save_course_lti_tool'> = {
    p_id: input.id,
    p_run_id: input.run_id,
    p_expected_version: input.expected_version,
    p_title: input.title,
    p_client_id: input.client_id,
    p_login_uri: input.login_uri,
    p_redirect_uri: input.redirect_uri,
    p_target_uri: input.target_uri,
    p_active: input.active,
  }
  const { error } = await client.rpc(
    'save_course_lti_tool' satisfies import('./scoped-rpc').NativeRpcName,
    args,
  )
  if (error) throw error
}

export async function reviewLtiSelection(
  client: SupabaseClient,
  id: string,
  action: 'read' | 'publish' | 'withdraw',
): Promise<LtiSelection> {
  requireOnline()
  const args: import('./scoped-rpc').NativeRpcArgs<'lti_deep_link_review'> = {
    p_id: id,
    p_action: action,
  }
  const { data, error } = await client.rpc(
    'lti_deep_link_review' satisfies import('./scoped-rpc').NativeRpcName,
    args,
  )
  if (error) throw error
  return data as LtiSelection
}

/** Initiate one same-tab flow and keep the second factor outside tool URLs. */
export async function beginLtiLaunch(
  client: SupabaseClient,
  input: { registration: string; resource?: string; mode?: 'select' },
): Promise<void> {
  requireOnline()
  const { data: initial } = await client.auth.getSession()
  if (!initial.session || !ltiSessionMatches(initial.session, initial.session)) {
    throw new Error('lti_session')
  }
  const proof = crypto.randomUUID()
  const { data, error } = await client.functions.invoke<LtiLaunchStart>('learning-lti', {
    body: {
      action: 'prepare',
      registration: input.registration,
      proof,
      resource: input.resource,
      mode: input.mode,
    },
  })
  if (error || !data || !isHttpsUrl(data.redirect)) throw new Error('lti_unavailable')
  const { data: current } = await client.auth.getSession()
  if (!ltiSessionMatches(initial.session, current.session)) throw new Error('lti_session')
  sessionStorage.setItem(
    ltiPendingKey,
    JSON.stringify({
      proof,
      hint: data.login_hint,
      actor: initial.session.user.id,
      boundary: ltiSessionBoundary(initial.session.access_token),
    }),
  )
  window.location.assign(data.redirect)
}

/** Build a minimal form POST without treating either the ID token or state as markup. */
export function deliverLtiLaunch(result: LtiLaunchResult): void {
  if (!isHttpsUrl(result.redirect)) throw new Error('lti_redirect')
  const form = document.createElement('form')
  form.method = 'POST'
  form.action = result.redirect
  form.hidden = true
  for (const [name, value] of [
    ['state', result.state],
    ['id_token', result.id_token],
  ] as const) {
    const input = document.createElement('input')
    input.type = 'hidden'
    input.name = name
    input.value = value
    form.append(input)
  }
  document.body.append(form)
  form.submit()
  form.remove()
}

/** Complete the tool's OIDC request in the originating authenticated browser tab. */
export async function completeLtiAuthorize(
  client: SupabaseClient,
  session: LtiAuthSession,
  search: string,
): Promise<void> {
  requireOnline()
  if (!session || !ltiSessionMatches(session, session)) throw new Error('lti_session')
  const fields = parseLtiAuthorizeQuery(search)
  let pending: { proof?: unknown; hint?: unknown; actor?: unknown; boundary?: unknown } | null = null
  try {
    pending = JSON.parse(sessionStorage.getItem(ltiPendingKey) ?? 'null')
  } catch {
    pending = null
  }
  const boundary = ltiSessionBoundary(session.access_token)
  if (
    !pending ||
    !boundary ||
    fields.login_hint !== pending.hint ||
    typeof pending.proof !== 'string' ||
    pending.actor !== session.user.id ||
    pending.boundary !== boundary
  ) {
    throw new Error('lti_browser')
  }
  let data: LtiLaunchResult | null
  let error: unknown
  try {
    const response = await withLtiSession(
      session,
      async () => (await client.auth.getSession()).data.session,
      () =>
        client.functions.invoke<LtiLaunchResult>('learning-lti', {
          body: { action: 'authorize', ...fields, proof: pending.proof },
        }),
    )
    data = response.data
    error = response.error
  } finally {
    sessionStorage.removeItem(ltiPendingKey)
  }
  if (error || !data || data.state !== fields.state) throw new Error('lti_authorization')
  const { data: current } = await client.auth.getSession()
  if (!ltiSessionMatches(session, current.session) || window.location.pathname !== '/lti/authorize') {
    throw new Error('lti_session')
  }
  deliverLtiLaunch(data)
}
