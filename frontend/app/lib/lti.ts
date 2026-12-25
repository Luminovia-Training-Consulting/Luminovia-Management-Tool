import type { SupabaseClient } from '@supabase/supabase-js'
import { withReadRetry } from './read-retry'
import { safeRandomUuid } from './random-uuid'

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
  const data = await withReadRetry(
    async () => {
      const request = client.rpc('course_lti_tools' satisfies import('./scoped-rpc').NativeRpcName, args)
      const { data, error, status } = signal ? await request.abortSignal(signal) : await request
      if (error) {
        throw typeof error === 'object' && error !== null && status !== undefined
          ? Object.assign(error, { status })
          : error
      }
      return data
    },
    { signal },
  )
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

export type LtiAgsGradeResult = {
  subject_id: string
  name: string
  score: number | null
  grading_progress: string
  comment: string | null
}

export type LtiAgsGradeLineItem = {
  id: string
  label: string
  maximum: number
  graded: number
  results: LtiAgsGradeResult[]
}

export type XapiDeliveryMonitor = {
  through: string | null
  reported_at: string | null
  submitted: number
  retries: number
  failure: string | null
}

export type XapiStatementsResult = {
  profile: string
  xapi_version: string
  statements: unknown[]
}

/** Configure RSA public JWK and NRPS membership access for an LTI 1.3 tool registration. */
export async function configureCourseLtiAdvantage(
  client: SupabaseClient,
  input: {
    registrationId: string
    expectedVersion: number
    publicKey: JsonWebKey | null
    nrps: boolean
  },
): Promise<number> {
  requireOnline()
  const { data, error } = await client.rpc('configure_course_lti_advantage', {
    p_registration_id: input.registrationId,
    p_expected_version: input.expectedVersion,
    p_public_key: input.publicKey,
    p_nrps: input.nrps,
  })
  if (error) throw error
  return Number(data)
}

/** Toggle LTI Assignment & Grade Services (AGS) for a tool registration. */
export async function configureCourseLtiAgs(
  client: SupabaseClient,
  input: {
    registrationId: string
    expectedVersion: number
    ags: boolean
  },
): Promise<number> {
  requireOnline()
  const { data, error } = await client.rpc('configure_course_lti_ags', {
    p_registration_id: input.registrationId,
    p_expected_version: input.expectedVersion,
    p_ags: input.ags,
  })
  if (error) throw error
  return Number(data)
}

/** Configure or clear the HTTPS Deep-Linking selector URI for an LTI 1.3 registration. */
export async function configureCourseLtiDeepLink(
  client: SupabaseClient,
  input: {
    registrationId: string
    expectedVersion: number
    selectorUri: string | null
  },
): Promise<number> {
  requireOnline()
  const { data, error } = await client.rpc('configure_course_lti_deep_link', {
    p_registration_id: input.registrationId,
    p_expected_version: input.expectedVersion,
    p_selector_uri: input.selectorUri,
  })
  if (error) throw error
  return Number(data)
}

/** Read paginated LTI AGS grade line items for a registration. */
export async function loadCourseLtiAgsGrades(
  client: SupabaseClient,
  input: {
    registrationId: string
    after?: string | null
    limit?: number
  },
  signal?: AbortSignal,
): Promise<LtiAgsGradeLineItem[]> {
  requireOnline()
  const limit = Math.min(20, Math.max(1, input.limit ?? 10))
  const data = await withReadRetry(
    async () => {
      const request = client.rpc('course_lti_ags_grades', {
        p_registration_id: input.registrationId,
        p_after: input.after ?? null,
        p_limit: limit,
      })
      const { data, error, status } = signal ? await request.abortSignal(signal) : await request
      if (error) {
        throw typeof error === 'object' && error !== null && status !== undefined
          ? Object.assign(error, { status })
          : error
      }
      return data
    },
    { signal },
  )
  return (Array.isArray(data) ? data : []) as LtiAgsGradeLineItem[]
}

/** Read the latest xAPI delivery monitor snapshot for a course run. */
export async function loadCourseXapiDeliveryMonitor(
  client: SupabaseClient,
  runId: string,
  signal?: AbortSignal,
): Promise<XapiDeliveryMonitor | null> {
  requireOnline()
  const data = await withReadRetry(
    async () => {
      const request = client.rpc('course_xapi_delivery_monitor', { p_run_id: runId })
      const { data, error, status } = signal ? await request.abortSignal(signal) : await request
      if (error) {
        throw typeof error === 'object' && error !== null && status !== undefined
          ? Object.assign(error, { status })
          : error
      }
      return data
    },
    { signal },
  )
  return (data ?? null) as XapiDeliveryMonitor | null
}

/** Export xAPI statements for a course run inside an explicit ISO time window (max 366 days). */
export async function loadCourseXapiStatements(
  client: SupabaseClient,
  input: {
    runId: string
    from: string
    until: string
  },
  signal?: AbortSignal,
): Promise<XapiStatementsResult> {
  requireOnline()
  const data = await withReadRetry(
    async () => {
      const request = client.rpc('course_xapi_statements', {
        p_run_id: input.runId,
        p_from: input.from,
        p_until: input.until,
      })
      const { data, error, status } = signal ? await request.abortSignal(signal) : await request
      if (error) {
        throw typeof error === 'object' && error !== null && status !== undefined
          ? Object.assign(error, { status })
          : error
      }
      return data
    },
    { signal },
  )
  return data as XapiStatementsResult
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
  const proof = safeRandomUuid()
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
  try {
    sessionStorage.setItem(
      ltiPendingKey,
      JSON.stringify({
        proof,
        hint: data.login_hint,
        actor: initial.session.user.id,
        boundary: ltiSessionBoundary(initial.session.access_token),
      }),
    )
  } catch {
    throw new Error('lti_browser')
  }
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
    try {
      sessionStorage.removeItem(ltiPendingKey)
    } catch {
      // Storage may be unavailable or restricted in private browsing.
    }
  }
  if (error || !data || data.state !== fields.state) throw new Error('lti_authorization')
  const { data: current } = await client.auth.getSession()
  if (!ltiSessionMatches(session, current.session) || window.location.pathname !== '/lti/authorize') {
    throw new Error('lti_session')
  }
  deliverLtiLaunch(data)
}

export type LtiDynamicRegistrationDraft = {
  initiation: string
  jwks: string
  key: string
  roster: boolean
  grades: boolean
}

export type LtiDynamicRegistrationInput = {
  course: string
  initiation: string
  jwks: string
  key: JsonWebKey
  roster: boolean
  grades: boolean
}

function isValidRsaPublicJwk(value: unknown): value is JsonWebKey {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false
  const record = value as Record<string, unknown>
  if (record.kty !== 'RSA') return false
  if (typeof record.kid !== 'string' || !record.kid.trim()) return false
  if (typeof record.n !== 'string' || !record.n.trim()) return false
  if (typeof record.e !== 'string' || !record.e.trim()) return false
  if ('alg' in record && record.alg === null) return false
  if ('use' in record && record.use === null) return false
  if ('d' in record && record.d !== undefined) return false
  return true
}

/** Validate HTTPS initiation/JWKS same-origin endpoints and RSA public JWK JSON. */
export function parseLtiDynamicRegistration(draft: LtiDynamicRegistrationDraft): {
  initiation: string
  jwks: string
  key: JsonWebKey
  roster: boolean
  grades: boolean
} {
  const initiationRaw = draft.initiation.trim()
  const jwksRaw = draft.jwks.trim()
  const keyRaw = draft.key.trim()
  if (!initiationRaw || initiationRaw.length > 1500 || !jwksRaw || jwksRaw.length > 1500) {
    throw new Error('lti_registration_url')
  }
  let initiationUrl: URL
  let jwksUrl: URL
  try {
    initiationUrl = new URL(initiationRaw)
    jwksUrl = new URL(jwksRaw)
  } catch {
    throw new Error('lti_registration_url')
  }
  if (
    initiationUrl.protocol !== 'https:' ||
    jwksUrl.protocol !== 'https:' ||
    initiationUrl.origin !== jwksUrl.origin
  ) {
    throw new Error('lti_registration_origin')
  }
  if (!keyRaw || keyRaw.length > 4096) {
    throw new Error('lti_registration_key')
  }
  let parsedKey: unknown
  try {
    parsedKey = JSON.parse(keyRaw)
  } catch {
    throw new Error('lti_registration_key')
  }
  if (!isValidRsaPublicJwk(parsedKey)) {
    throw new Error('lti_registration_key')
  }
  return {
    initiation: initiationUrl.href,
    jwks: jwksUrl.href,
    key: parsedKey,
    roster: Boolean(draft.roster),
    grades: Boolean(draft.grades),
  }
}

/** Prepare an LTI 1.3 dynamic registration handoff and verify the provider redirect origin. */
export async function beginLtiDynamicRegistration(
  client: SupabaseClient,
  input: LtiDynamicRegistrationInput,
): Promise<string> {
  requireOnline()
  if (!isUuid(input.course)) throw new Error('lti_registration')
  const initiationUrl = new URL(input.initiation)
  const jwksUrl = new URL(input.jwks)
  if (
    initiationUrl.protocol !== 'https:' ||
    jwksUrl.protocol !== 'https:' ||
    initiationUrl.origin !== jwksUrl.origin
  ) {
    throw new Error('lti_registration_origin')
  }
  if (!isValidRsaPublicJwk(input.key)) throw new Error('lti_registration_key')
  const { data, error } = await client.functions.invoke<{ redirect: string }>('learning-lti', {
    body: {
      action: 'register',
      course: input.course,
      initiation: initiationUrl.href,
      jwks: jwksUrl.href,
      key: input.key,
      roster: Boolean(input.roster),
      grades: Boolean(input.grades),
    },
  })
  if (error || !data || typeof data.redirect !== 'string' || !isHttpsUrl(data.redirect)) {
    throw new Error('lti_registration')
  }
  if (new URL(data.redirect).origin !== initiationUrl.origin) {
    throw new Error('lti_registration')
  }
  return data.redirect
}
