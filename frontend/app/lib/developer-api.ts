import { deCollator } from './format-cache'
import { withReadRetry } from './read-retry'

export const HTTP_METHODS = ['get', 'post', 'put', 'patch', 'delete', 'head', 'options'] as const
export type ApiHttpMethod = (typeof HTTP_METHODS)[number]

export type OpenApiInfo = {
  title?: string
  version?: string
  description?: string
}

export type OpenApiDocument = {
  openapi: string
  info?: OpenApiInfo
  paths: Record<string, Record<string, unknown>>
  servers?: Array<{ url?: string; description?: string }>
  components?: Record<string, unknown>
}

export type ApiParameter = {
  name: string
  in: string
  required?: boolean
  description?: string
  schema?: unknown
}

export type ApiOperation = {
  id: string
  method: ApiHttpMethod
  path: string
  tag: string
  summary: string
  description: string
  parameters: ApiParameter[]
  requestBody?: unknown
  responses?: Record<string, unknown>
}

export type ExplorerExecutionInput = {
  backendUrl: string
  accessToken?: string | null
  apikey?: string | null
  allowedOrigins?: readonly string[]
  doc?: OpenApiDocument
  path: string
  method: string
  queryParams?: Record<string, string | number | boolean | null | undefined>
  jsonBody?: string
  signal?: AbortSignal
}

export type ExplorerExecutionResult = {
  ok: boolean
  status: number
  statusText: string
  headers: Record<string, string>
  text: string
  json?: unknown
  error?: string
  durationMs?: number
}

export class OpenApiLoadError extends Error {
  status?: number
  constructor(message: string, status?: number) {
    super(message)
    this.name = 'OpenApiLoadError'
    this.status = status
  }
}

const LOCAL_HOSTS = new Set(['localhost', '127.0.0.1', '[::1]'])
const REDACTED_HEADERS = new Set(['authorization', 'proxy-authorization', 'set-cookie', 'cookie', 'apikey'])
const METHOD_SET = new Set<string>(HTTP_METHODS)

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isHttpMethod(value: string): value is ApiHttpMethod {
  return METHOD_SET.has(value)
}

function hasControlChars(value: string): boolean {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i)
    if (code <= 0x1f || code === 0x7f) return true
  }
  return false
}

function hasTraversalOrUnsafePath(path: string): boolean {
  if (!path.startsWith('/') || path.startsWith('//')) return true
  if (path.includes('\\') || path.includes('?') || path.includes('#')) return true
  if (hasControlChars(path)) return true
  const rawSegments = path.split('/')
  for (const segment of rawSegments) {
    if (segment === '.' || segment === '..') return true
    let decoded: string
    try {
      decoded = decodeURIComponent(segment)
    } catch {
      return true
    }
    if (
      decoded === '.' ||
      decoded === '..' ||
      decoded.includes('/') ||
      decoded.includes('\\') ||
      hasControlChars(decoded)
    ) {
      return true
    }
  }
  return false
}

function resolveLocalRef(ref: string, doc: OpenApiDocument): unknown {
  if (!ref.startsWith('#/components/')) return undefined
  const segments = ref.slice(2).split('/')
  let current: unknown = doc
  for (const rawSegment of segments) {
    if (!isRecord(current)) return undefined
    let segment: string
    try {
      segment = decodeURIComponent(rawSegment).replace(/~1/g, '/').replace(/~0/g, '~')
    } catch {
      return undefined
    }
    if (segment === '__proto__' || segment === 'constructor' || segment === 'prototype') {
      return undefined
    }
    if (!Object.hasOwn(current, segment)) return undefined
    current = current[segment]
  }
  return current
}

export function dereferenceOpenApiNode(
  node: unknown,
  doc: OpenApiDocument,
  seen: ReadonlySet<string> = new Set(),
): unknown {
  if (Array.isArray(node)) {
    return node.map((item) => dereferenceOpenApiNode(item, doc, seen))
  }
  if (!isRecord(node)) return node
  if (typeof node.$ref === 'string' && node.$ref.startsWith('#/components/')) {
    const ref = node.$ref
    if (seen.has(ref)) return { $ref: ref }
    const target = resolveLocalRef(ref, doc)
    if (target === undefined) return node
    const nextSeen = new Set(seen)
    nextSeen.add(ref)
    const resolved = dereferenceOpenApiNode(target, doc, nextSeen)
    if (!isRecord(resolved)) return resolved
    const siblingKeys = Object.keys(node).filter((key) => key !== '$ref')
    if (!siblingKeys.length) return resolved
    const siblings: Record<string, unknown> = {}
    for (const key of siblingKeys) {
      siblings[key] = dereferenceOpenApiNode(node[key], doc, seen)
    }
    return { ...resolved, ...siblings }
  }
  const output: Record<string, unknown> = {}
  for (const [key, value] of Object.entries(node)) {
    output[key] = dereferenceOpenApiNode(value, doc, seen)
  }
  return output
}

function parseParameter(value: unknown, doc: OpenApiDocument): ApiParameter | null {
  const candidate =
    isRecord(value) && typeof value.$ref === 'string' ? dereferenceOpenApiNode(value, doc) : value
  if (!isRecord(candidate)) return null
  if (typeof candidate.name !== 'string' || !candidate.name.trim()) return null
  if (typeof candidate.in !== 'string' || !candidate.in.trim()) return null
  return {
    name: candidate.name,
    in: candidate.in,
    ...(typeof candidate.required === 'boolean' ? { required: candidate.required } : {}),
    ...(typeof candidate.description === 'string' ? { description: candidate.description } : {}),
    ...('schema' in candidate ? { schema: dereferenceOpenApiNode(candidate.schema, doc) } : {}),
  }
}

export function isOpenApiDocument(value: unknown): value is OpenApiDocument {
  if (!isRecord(value)) return false
  if (typeof value.openapi !== 'string' || !/^3\.\d+(?:\.\d+)?/.test(value.openapi.trim())) {
    return false
  }
  if (!isRecord(value.paths)) return false
  for (const [pathKey, pathItem] of Object.entries(value.paths)) {
    if (typeof pathKey !== 'string' || !isRecord(pathItem)) return false
  }
  return true
}

export async function loadOpenApiDocument(url: string, signal?: AbortSignal): Promise<OpenApiDocument> {
  if (typeof url !== 'string' || !url.trim()) {
    throw new OpenApiLoadError('invalid_openapi_url')
  }
  const response = await withReadRetry(
    async () => {
      const res = await fetch(url, {
        cache: 'no-store',
        credentials: 'omit',
        redirect: 'error',
        signal,
      })
      if (!res.ok) {
        throw new OpenApiLoadError(`openapi_http_${res.status}`, res.status)
      }
      return res
    },
    { signal },
  )
  const contentType = response.headers.get('content-type')?.toLowerCase() ?? ''
  if (contentType.includes('text/html')) {
    throw new OpenApiLoadError('invalid_openapi_content_type', response.status)
  }
  let payload: unknown
  try {
    payload = await response.json()
  } catch {
    throw new OpenApiLoadError('invalid_openapi_json')
  }
  if (!isOpenApiDocument(payload)) {
    throw new OpenApiLoadError('invalid_openapi_document')
  }
  return payload
}

export function listApiOperations(doc: OpenApiDocument): ApiOperation[] {
  const operations: ApiOperation[] = []
  for (const [path, pathItem] of Object.entries(doc.paths)) {
    if (!isRecord(pathItem)) continue
    const sharedParams = Array.isArray(pathItem.parameters)
      ? pathItem.parameters
          .map((item) => parseParameter(item, doc))
          .filter((item): item is ApiParameter => item !== null)
      : []
    for (const method of HTTP_METHODS) {
      if (!Object.hasOwn(pathItem, method)) continue
      const entry = pathItem[method]
      if (!isRecord(entry)) continue
      const opParams = Array.isArray(entry.parameters)
        ? entry.parameters
            .map((item) => parseParameter(item, doc))
            .filter((item): item is ApiParameter => item !== null)
        : []
      const mergedParams = new Map<string, ApiParameter>()
      for (const param of [...sharedParams, ...opParams]) {
        mergedParams.set(`${param.in}:${param.name}`, param)
      }
      const tags = Array.isArray(entry.tags)
        ? entry.tags.filter((item): item is string => typeof item === 'string' && item.trim().length > 0)
        : []
      const resolvedResponses = isRecord(entry.responses)
        ? dereferenceOpenApiNode(entry.responses, doc)
        : undefined
      operations.push({
        id: `${method}:${path}`,
        method,
        path,
        tag: tags[0] ?? 'Allgemein',
        summary: typeof entry.summary === 'string' ? entry.summary : '',
        description: typeof entry.description === 'string' ? entry.description : '',
        parameters: [...mergedParams.values()],
        ...(entry.requestBody !== undefined
          ? { requestBody: dereferenceOpenApiNode(entry.requestBody, doc) }
          : {}),
        ...(isRecord(resolvedResponses) ? { responses: resolvedResponses } : {}),
      })
    }
  }
  return operations.sort((a, b) => {
    const tagCmp = deCollator.compare(a.tag, b.tag)
    if (tagCmp !== 0) return tagCmp
    const pathCmp = deCollator.compare(a.path, b.path)
    if (pathCmp !== 0) return pathCmp
    return HTTP_METHODS.indexOf(a.method) - HTTP_METHODS.indexOf(b.method)
  })
}

/** Substitute OpenAPI `{param}` segments with URL-encoded values and report missing parameters. */
export function substitutePathTemplate(
  template: string,
  params: Record<string, string | number | boolean | null | undefined>,
): { path: string; missing: string[] } {
  const missing: string[] = []
  const path = template.replace(/\{([^/{}]+)\}/g, (_match, rawName: string) => {
    const value = params[rawName]
    const text = value === undefined || value === null ? '' : String(value).trim()
    if (!text) {
      missing.push(rawName)
      return `{${rawName}}`
    }
    return encodeURIComponent(text)
  })
  return { path, missing }
}

function matchesPathTemplate(concretePath: string, template: string): boolean {
  if (!template.includes('{')) return false
  const actualSegments = concretePath.split('/')
  const templateSegments = template.split('/')
  if (actualSegments.length !== templateSegments.length) return false
  for (let i = 0; i < templateSegments.length; i++) {
    const tpl = templateSegments[i]!
    const actual = actualSegments[i]!
    if (/^\{[^/{}]+\}$/.test(tpl)) {
      if (!actual) return false
      continue
    }
    if (actual !== tpl) return false
  }
  return true
}

/** Build a copyable cURL command for an OpenAPI operation. */
export function buildApiCurlSnippet(url: string, method: ApiHttpMethod, body: string): string {
  const parts = [`curl -sS -X ${method.toUpperCase()}`, `-H "Authorization: Bearer $TOKEN"`]
  const trimmed = body.trim()
  if (trimmed) {
    parts.push(`-H "Content-Type: application/json"`, `-d '${trimmed.replaceAll("'", "'\\''")}'`)
  }
  parts.push(`"${url}"`)
  return parts.join(' ')
}

/** Build a copyable JavaScript fetch snippet for an OpenAPI operation. */
export function buildApiFetchSnippet(url: string, method: ApiHttpMethod, body: string): string {
  const trimmed = body.trim()
  const opts: string[] = [
    `  method: '${method.toUpperCase()}',`,
    `  headers: { Authorization: \`Bearer \${token}\`${trimmed ? `, 'Content-Type': 'application/json'` : ''} },`,
  ]
  if (trimmed) opts.push(`  body: JSON.stringify(${trimmed}),`)
  return `const res = await fetch('${url}', {\n${opts.join('\n')}\n})`
}

export function allowedExplorerRequest(path: string, method: string, doc: OpenApiDocument): boolean {
  if (typeof path !== 'string' || typeof method !== 'string') return false
  if (hasTraversalOrUnsafePath(path)) return false
  const verb = method.toLowerCase()
  if (!isHttpMethod(verb)) return false
  if (!isRecord(doc.paths)) return false
  if (Object.hasOwn(doc.paths, path)) {
    const pathItem = doc.paths[path]
    return isRecord(pathItem) && Object.hasOwn(pathItem, verb) && isRecord(pathItem[verb])
  }
  for (const [template, pathItem] of Object.entries(doc.paths)) {
    if (!matchesPathTemplate(path, template)) continue
    if (isRecord(pathItem) && Object.hasOwn(pathItem, verb) && isRecord(pathItem[verb])) {
      return true
    }
  }
  return false
}

export function parseQueryString(raw: string): Record<string, string> {
  const result: Record<string, string> = {}
  const trimmed = raw.trim().replace(/^\?/, '')
  if (!trimmed) return result
  const params = new URLSearchParams(trimmed)
  for (const [key, value] of params.entries()) {
    if (key.trim()) result[key.trim()] = value
  }
  return result
}

export function resolveOpenApiBaseUrl(
  doc: Pick<OpenApiDocument, 'servers'> | undefined,
  fallbackUrl: string,
  browserOrigin?: string,
): string {
  const origin =
    browserOrigin ??
    (typeof globalThis.location !== 'undefined' && typeof globalThis.location.origin === 'string'
      ? globalThis.location.origin
      : undefined)
  const serverUrl = doc?.servers?.[0]?.url?.trim() ?? ''
  const fallback = fallbackUrl.trim()
  const candidates = [serverUrl, fallback].filter(Boolean)
  for (const candidate of candidates) {
    try {
      const parsed = origin ? new URL(candidate, origin) : new URL(candidate)
      if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') continue
      if (parsed.username || parsed.password || parsed.search || parsed.hash) continue
      return parsed.href.replace(/\/+$/, '')
    } catch {
      // Try next candidate or fall back to origin.
    }
  }
  return origin ? origin.replace(/\/+$/, '') : ''
}

function resolveAllowedBackend(backendUrl: string, allowedOrigins?: readonly string[]): URL | null {
  if (typeof backendUrl !== 'string' || !backendUrl.trim()) return null
  const browserOrigin =
    typeof globalThis.location !== 'undefined' && typeof globalThis.location.origin === 'string'
      ? globalThis.location.origin
      : undefined
  let parsed: URL
  try {
    parsed = browserOrigin ? new URL(backendUrl, browserOrigin) : new URL(backendUrl)
  } catch {
    return null
  }
  if (parsed.username || parsed.password || parsed.search || parsed.hash) return null
  if (
    parsed.protocol !== 'https:' &&
    !(parsed.protocol === 'http:' && (LOCAL_HOSTS.has(parsed.hostname) || parsed.origin === browserOrigin))
  ) {
    return null
  }
  const permitted = new Set<string>()
  if (browserOrigin) permitted.add(browserOrigin)
  if (allowedOrigins) {
    for (const candidate of allowedOrigins) {
      if (!candidate) continue
      try {
        permitted.add(new URL(candidate).origin)
      } catch {
        // Ignore malformed configured origin entries.
      }
    }
  }
  if (permitted.size > 0 && !permitted.has(parsed.origin)) return null
  return parsed
}

function sanitizeResponseHeaders(headers: Headers): Record<string, string> {
  const output: Record<string, string> = {}
  headers.forEach((value, key) => {
    const normalized = key.toLowerCase()
    if (REDACTED_HEADERS.has(normalized)) return
    output[normalized] = value
  })
  return output
}

export async function executeExplorerRequest(
  input: ExplorerExecutionInput,
): Promise<ExplorerExecutionResult> {
  const verb = typeof input.method === 'string' ? input.method.toLowerCase() : ''
  if (!isHttpMethod(verb) || hasTraversalOrUnsafePath(input.path)) {
    return {
      ok: false,
      status: 0,
      statusText: '',
      headers: {},
      text: '',
      error: 'Anfrageziel ist nicht zulässig.',
    }
  }
  if (input.doc && !allowedExplorerRequest(input.path, verb, input.doc)) {
    return {
      ok: false,
      status: 0,
      statusText: '',
      headers: {},
      text: '',
      error: 'Diese Operation ist im geladenen Dokument nicht freigegeben.',
    }
  }
  const backend = resolveAllowedBackend(input.backendUrl, input.allowedOrigins)
  if (!backend) {
    return {
      ok: false,
      status: 0,
      statusText: '',
      headers: {},
      text: '',
      error: 'Backend-Zieladresse ist nicht zulässig.',
    }
  }
  const rootPath = backend.pathname.replace(/\/+$/, '')
  const target = new URL(backend.href)
  target.pathname = rootPath + input.path
  if (target.origin !== backend.origin || !target.pathname.startsWith(rootPath + '/')) {
    return {
      ok: false,
      status: 0,
      statusText: '',
      headers: {},
      text: '',
      error: 'Anfrageziel ist nicht zulässig.',
    }
  }
  if (input.queryParams) {
    for (const [key, value] of Object.entries(input.queryParams)) {
      if (!key.trim() || value === undefined || value === null || value === '') continue
      target.searchParams.set(key.trim(), String(value))
    }
  }

  const headers: Record<string, string> = {
    Accept: 'application/json, text/plain;q=0.9, */*;q=0.5',
  }
  if (input.accessToken) {
    headers.Authorization = `Bearer ${input.accessToken}`
  }
  if (input.apikey) {
    headers.apikey = input.apikey
  }

  let body: string | undefined
  if (verb !== 'get' && verb !== 'head' && input.jsonBody && input.jsonBody.trim()) {
    try {
      const parsedBody: unknown = JSON.parse(input.jsonBody)
      body = JSON.stringify(parsedBody)
      headers['Content-Type'] = 'application/json'
    } catch {
      return {
        ok: false,
        status: 0,
        statusText: '',
        headers: {},
        text: '',
        error: 'Ungültiger JSON-Inhalt im Anfragekörper.',
      }
    }
  }

  const startedAt = performance.now()
  try {
    const response = await fetch(target.href, {
      method: verb.toUpperCase(),
      headers,
      ...(body !== undefined ? { body } : {}),
      credentials: 'omit',
      redirect: 'error',
      signal: input.signal,
    })
    const text = await response.text()
    const durationMs = Math.round(performance.now() - startedAt)
    const contentType = response.headers.get('content-type')?.toLowerCase() ?? ''
    if (contentType.includes('text/html')) {
      return {
        ok: false,
        status: response.status,
        statusText: response.statusText,
        headers: sanitizeResponseHeaders(response.headers),
        text,
        durationMs,
        error: 'Unerwartete HTML-Antwort.',
      }
    }
    let json: unknown
    if (
      text.trim() &&
      (contentType.includes('json') || text.trim().startsWith('{') || text.trim().startsWith('['))
    ) {
      try {
        json = JSON.parse(text)
      } catch {
        // Leave non-JSON body in text only.
      }
    }
    return {
      ok: response.ok,
      status: response.status,
      statusText: response.statusText,
      headers: sanitizeResponseHeaders(response.headers),
      text,
      durationMs,
      ...(json !== undefined ? { json } : {}),
    }
  } catch (cause) {
    const aborted = cause instanceof Error && cause.name === 'AbortError'
    const durationMs = Math.round(performance.now() - startedAt)
    return {
      ok: false,
      status: 0,
      statusText: '',
      headers: {},
      text: '',
      durationMs,
      error: aborted ? 'Anfrage abgebrochen.' : 'Anfrage konnte nicht ausgeführt werden.',
    }
  }
}
