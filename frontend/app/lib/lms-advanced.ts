import { recordResponseRequestId } from './request-correlation'
import { readStorageJson, removeStorage, writeStorageJson } from './storage'

export type RichBlockKind = 'note' | 'practice' | 'checklist' | 'video' | 'callout'

export const richBlockLabels: Readonly<Record<RichBlockKind, string>> = {
  note: 'Hinweis',
  practice: 'Übung',
  checklist: 'Checkliste',
  video: 'Video',
  callout: 'Hervorhebung',
}

export const richBlockIcons: Readonly<Record<RichBlockKind, string>> = {
  note: 'i-lucide-info',
  practice: 'i-lucide-pen-tool',
  checklist: 'i-lucide-check-square',
  video: 'i-lucide-play-circle',
  callout: 'i-lucide-sparkles',
}

export function isRichBlockKind(value: string): value is RichBlockKind {
  return (
    value === 'note' ||
    value === 'practice' ||
    value === 'checklist' ||
    value === 'video' ||
    value === 'callout'
  )
}

export interface DripScheduleRule {
  unlock_at?: string | null
  days_after_enrolment?: number | null
  prerequisite_lesson_id?: string | null
}

export interface DripEvalContext {
  now?: string | Date
  enrolledAt?: string | null
  completedLessonIds?: readonly string[]
}

export interface DripEvaluation {
  unlocked: boolean
  unlockOn: string | null
  daysRemaining: number
  reason: 'open' | 'date' | 'enrolment_offset' | 'prerequisite' | null
  prerequisiteLessonId: string | null
}

const MS_PER_DAY = 86_400_000

function parseUtcDayMs(raw: string | Date | null | undefined): number | null {
  if (!raw) return null
  if (raw instanceof Date) {
    if (Number.isNaN(raw.getTime())) return null
    return Date.UTC(raw.getUTCFullYear(), raw.getUTCMonth(), raw.getUTCDate())
  }
  const trimmed = raw.trim()
  const dateOnly = /^(\d{4})-(\d{2})-(\d{2})$/.exec(trimmed)
  if (dateOnly) {
    const year = Number(dateOnly[1])
    const month = Number(dateOnly[2])
    const day = Number(dateOnly[3])
    const ms = Date.UTC(year, month - 1, day)
    const check = new Date(ms)
    if (check.getUTCFullYear() !== year || check.getUTCMonth() !== month - 1 || check.getUTCDate() !== day) {
      return null
    }
    return ms
  }
  const parsed = new Date(trimmed)
  if (Number.isNaN(parsed.getTime())) return null
  return Date.UTC(parsed.getUTCFullYear(), parsed.getUTCMonth(), parsed.getUTCDate())
}

function formatUtcDate(dayMs: number): string {
  const date = new Date(dayMs)
  const y = String(date.getUTCFullYear()).padStart(4, '0')
  const m = String(date.getUTCMonth() + 1).padStart(2, '0')
  const d = String(date.getUTCDate()).padStart(2, '0')
  return `${y}-${m}-${d}`
}

export function evaluateDripUnlock(
  rule: DripScheduleRule | null | undefined,
  ctx: DripEvalContext = {},
): DripEvaluation {
  if (!rule) {
    return { unlocked: true, unlockOn: null, daysRemaining: 0, reason: 'open', prerequisiteLessonId: null }
  }
  const todayMs = parseUtcDayMs(ctx.now ?? new Date()) ?? parseUtcDayMs(new Date())!
  const fixedMs = parseUtcDayMs(rule.unlock_at)
  const enrolledMs = parseUtcDayMs(ctx.enrolledAt)
  const hasOffset =
    typeof rule.days_after_enrolment === 'number' &&
    Number.isFinite(rule.days_after_enrolment) &&
    rule.days_after_enrolment > 0
  const offsetDays = hasOffset ? Math.floor(rule.days_after_enrolment!) : 0
  const offsetMs = enrolledMs !== null && hasOffset ? enrolledMs + offsetDays * MS_PER_DAY : null

  let targetMs: number | null = null
  let timeReason: 'date' | 'enrolment_offset' | null = null
  if (fixedMs !== null && offsetMs !== null) {
    if (offsetMs > fixedMs) {
      targetMs = offsetMs
      timeReason = 'enrolment_offset'
    } else {
      targetMs = fixedMs
      timeReason = 'date'
    }
  } else if (fixedMs !== null) {
    targetMs = fixedMs
    timeReason = 'date'
  } else if (offsetMs !== null) {
    targetMs = offsetMs
    timeReason = 'enrolment_offset'
  }

  const prerequisiteId = rule.prerequisite_lesson_id?.trim() || null
  const completedSet = new Set((ctx.completedLessonIds ?? []).map((id) => id.toLowerCase()))
  const prerequisiteMissing = Boolean(prerequisiteId && !completedSet.has(prerequisiteId.toLowerCase()))

  if (targetMs !== null && targetMs > todayMs) {
    const daysRemaining = Math.ceil((targetMs - todayMs) / MS_PER_DAY)
    return {
      unlocked: false,
      unlockOn: formatUtcDate(targetMs),
      daysRemaining,
      reason: timeReason,
      prerequisiteLessonId: prerequisiteMissing ? prerequisiteId : null,
    }
  }

  if (prerequisiteMissing) {
    return {
      unlocked: false,
      unlockOn: targetMs !== null ? formatUtcDate(targetMs) : null,
      daysRemaining: 0,
      reason: 'prerequisite',
      prerequisiteLessonId: prerequisiteId,
    }
  }

  return {
    unlocked: true,
    unlockOn: targetMs !== null ? formatUtcDate(targetMs) : null,
    daysRemaining: 0,
    reason: 'open',
    prerequisiteLessonId: null,
  }
}

export const AUTO_COMPLETE_WATCH_PERCENT = 90
export const MIN_PLAYBACK_RATE_HUNDREDTHS = 25
export const MAX_PLAYBACK_RATE_HUNDREDTHS = 400

export interface LessonProgressInput {
  course_run_id: string
  lesson_id: string
  position_secs: number
  duration_secs: number
  completed?: boolean
  playback_rate_hundredths?: number
}

export interface LessonProgressSummary {
  course_run_id: string
  lesson_id: string
  position_secs: number
  duration_secs: number
  watch_ratio: number
  watched_percent: number
  auto_completed: boolean
  playback_rate_hundredths: number
}

export function evaluateLessonProgress(input: LessonProgressInput): LessonProgressSummary {
  const durationSecs =
    Number.isFinite(input.duration_secs) && input.duration_secs > 0 ? Math.floor(input.duration_secs) : 0
  const rawPosition =
    Number.isFinite(input.position_secs) && input.position_secs > 0 ? Math.floor(input.position_secs) : 0
  const positionSecs = durationSecs > 0 ? Math.min(rawPosition, durationSecs) : rawPosition
  const rawRate = input.playback_rate_hundredths ?? 100
  const rate = Number.isFinite(rawRate)
    ? Math.max(MIN_PLAYBACK_RATE_HUNDREDTHS, Math.min(MAX_PLAYBACK_RATE_HUNDREDTHS, Math.round(rawRate)))
    : 100
  const completed = Boolean(input.completed)
  const watchRatio =
    durationSecs === 0 ? (completed ? 1 : 0) : Math.max(0, Math.min(1, positionSecs / durationSecs))
  const watchedPercent =
    durationSecs === 0
      ? completed
        ? 100
        : 0
      : Math.min(100, Math.floor((positionSecs * 100) / durationSecs))
  const autoCompleted = completed || watchedPercent >= AUTO_COMPLETE_WATCH_PERCENT
  return {
    course_run_id: input.course_run_id,
    lesson_id: input.lesson_id,
    position_secs: positionSecs,
    duration_secs: durationSecs,
    watch_ratio: watchRatio,
    watched_percent: watchedPercent,
    auto_completed: autoCompleted,
    playback_rate_hundredths: rate,
  }
}

export const SCORM_2004_MAX_LOCATION_CHARS = 1000
export const SCORM_2004_MAX_SUSPEND_DATA_BYTES = 65_536

export type Scorm2004CompletionStatus = 'completed' | 'incomplete' | 'not attempted' | 'unknown'
export type Scorm2004SuccessStatus = 'passed' | 'failed' | 'unknown'

export interface Scorm2004Cmi {
  completion_status: Scorm2004CompletionStatus
  success_status: Scorm2004SuccessStatus
  score_scaled: number | null
  score_raw: number | null
  score_min: number | null
  score_max: number | null
  progress_measure: number | null
  session_time: string
  total_time: string
  location: string
  suspend_data: string
  exit: '' | 'time-out' | 'suspend' | 'logout' | 'normal'
}

const SECS_PER_YEAR = 31_557_600
const SECS_PER_MONTH = 2_629_800
const SECS_PER_DAY = 86_400
const SECS_PER_WEEK = 604_800

export function parseIso8601DurationSeconds(raw: string): number | null {
  if (typeof raw !== 'string' || !raw.startsWith('P') || raw.length < 2) return null
  const body = raw.slice(1)
  const parts = body.split('T')
  if (parts.length > 2) return null
  const datePart = parts[0] ?? ''
  const timePart = parts.length === 2 ? parts[1] : undefined
  if (timePart !== undefined && timePart.length === 0) return null

  let total = 0
  let sawComponent = false

  if (datePart.length > 0) {
    let lastRank = 0
    const weekMatch = /^(\d+)W$/.exec(datePart)
    if (weekMatch) {
      if (timePart !== undefined) return null
      total += Number(weekMatch[1]) * SECS_PER_WEEK
      sawComponent = true
    } else {
      const tokenRe = /(\d+)([YMD])/g
      let consumed = 0
      for (const match of datePart.matchAll(tokenRe)) {
        if ((match.index ?? -1) !== consumed) return null
        consumed += match[0].length
        const value = Number(match[1])
        const unit = match[2]
        const rank = unit === 'Y' ? 1 : unit === 'M' ? 2 : 3
        if (rank <= lastRank || !Number.isFinite(value)) return null
        lastRank = rank
        total += value * (unit === 'Y' ? SECS_PER_YEAR : unit === 'M' ? SECS_PER_MONTH : SECS_PER_DAY)
        sawComponent = true
      }
      if (consumed !== datePart.length) return null
    }
  }

  if (timePart !== undefined) {
    let lastRank = 0
    const tokenRe = /(\d+(?:\.\d+)?)([HMS])/g
    let consumed = 0
    for (const match of timePart.matchAll(tokenRe)) {
      if ((match.index ?? -1) !== consumed) return null
      consumed += match[0].length
      const numRaw = match[1]!
      const unit = match[2]!
      if (numRaw.includes('.') && unit !== 'S') return null
      const value = Number(numRaw)
      const rank = unit === 'H' ? 1 : unit === 'M' ? 2 : 3
      if (rank <= lastRank || !Number.isFinite(value)) return null
      lastRank = rank
      total += value * (unit === 'H' ? 3600 : unit === 'M' ? 60 : 1)
      sawComponent = true
    }
    if (consumed !== timePart.length) return null
  }

  return sawComponent && Number.isFinite(total) && total >= 0 ? total : null
}

export function formatIso8601Duration(seconds: number): string {
  const safeSecs = Number.isFinite(seconds) && seconds > 0 ? seconds : 0
  const totalCs = Math.round(safeSecs * 100)
  if (totalCs === 0) return 'PT0S'
  const hours = Math.floor(totalCs / 360_000)
  const remAfterH = totalCs % 360_000
  const minutes = Math.floor(remAfterH / 6_000)
  const remAfterM = remAfterH % 6_000
  const secs = Math.floor(remAfterM / 100)
  const cs = remAfterM % 100
  let out = 'PT'
  if (hours > 0) out += `${hours}H`
  if (minutes > 0) out += `${minutes}M`
  if (cs > 0) {
    const frac = cs % 10 === 0 ? String(cs / 10) : String(cs).padStart(2, '0')
    out += `${secs}.${frac}S`
  } else if (secs > 0) {
    out += `${secs}S`
  }
  return out
}

function truncateUtf8Bytes(input: string, maxBytes: number): string {
  const encoder = new TextEncoder()
  if (encoder.encode(input).length <= maxBytes) return input
  let bytes = 0
  let out = ''
  for (const ch of input) {
    const size = encoder.encode(ch).length
    if (bytes + size > maxBytes) break
    out += ch
    bytes += size
  }
  return out
}

function clampFinite(value: number | null | undefined, min: number, max: number): number | null {
  if (typeof value !== 'number' || !Number.isFinite(value)) return null
  return Math.max(min, Math.min(max, value))
}

function parseCompletionStatus(raw: string | null | undefined): Scorm2004CompletionStatus {
  const normalized = (raw ?? '').trim()
  if (normalized === 'completed') return 'completed'
  if (normalized === 'incomplete') return 'incomplete'
  if (normalized === 'not attempted' || normalized === 'not_attempted') return 'not attempted'
  return 'unknown'
}

function parseSuccessStatus(raw: string | null | undefined): Scorm2004SuccessStatus {
  const normalized = (raw ?? '').trim()
  if (normalized === 'passed' || normalized === 'failed') return normalized
  return 'unknown'
}

function parseScorm2004Exit(raw: string | null | undefined): Scorm2004Cmi['exit'] {
  if (raw === 'time-out' || raw === 'suspend' || raw === 'logout' || raw === 'normal') return raw
  return ''
}

function finiteNumber(value: number | null | undefined): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null
}

export function normalizeScorm2004Cmi(input: Partial<Scorm2004Cmi> = {}): Scorm2004Cmi {
  const scoreRaw = finiteNumber(input.score_raw)
  let scoreMin = finiteNumber(input.score_min)
  let scoreMax = finiteNumber(input.score_max)
  if (scoreMin !== null && scoreMax !== null && scoreMin > scoreMax) {
    scoreMin = null
    scoreMax = null
  }
  const sessionSecs = input.session_time ? parseIso8601DurationSeconds(input.session_time) : null
  const totalSecs = input.total_time ? parseIso8601DurationSeconds(input.total_time) : null
  const locationChars = [...(input.location ?? '')]
  const location =
    locationChars.length > SCORM_2004_MAX_LOCATION_CHARS
      ? locationChars.slice(0, SCORM_2004_MAX_LOCATION_CHARS).join('')
      : (input.location ?? '')
  return {
    completion_status: parseCompletionStatus(input.completion_status),
    success_status: parseSuccessStatus(input.success_status),
    score_scaled: clampFinite(input.score_scaled, -1, 1),
    score_raw: scoreRaw,
    score_min: scoreMin,
    score_max: scoreMax,
    progress_measure: clampFinite(input.progress_measure, 0, 1),
    session_time: sessionSecs !== null ? formatIso8601Duration(sessionSecs) : 'PT0S',
    total_time: totalSecs !== null ? formatIso8601Duration(totalSecs) : 'PT0S',
    location,
    suspend_data: truncateUtf8Bytes(input.suspend_data ?? '', SCORM_2004_MAX_SUSPEND_DATA_BYTES),
    exit: parseScorm2004Exit(input.exit),
  }
}

export interface Scorm2004ApiBridge {
  Initialize(parameter: string): 'true' | 'false'
  Terminate(parameter: string): 'true' | 'false'
  GetValue(element: string): string
  SetValue(element: string, value: string): 'true' | 'false'
  Commit(parameter: string): 'true' | 'false'
  GetLastError(): string
  GetErrorString(errorCode: string): string
  GetDiagnostic(errorCode: string): string
}

const SCORM_2004_ERRORS: Readonly<Record<string, string>> = {
  '0': 'No Error',
  '101': 'General Exception',
  '103': 'Already Initialized',
  '104': 'Content Instance Terminated',
  '112': 'Termination Before Initialization',
  '122': 'Retrieve Data Before Initialization',
  '132': 'Store Data Before Initialization',
  '142': 'Commit Before Initialization',
  '201': 'General Argument Error',
  '401': 'Undefined Data Model Element',
  '404': 'Data Model Element Is Read Only',
  '406': 'Data Model Element Type Mismatch',
  '407': 'Data Model Element Value Out Of Range',
}

export function createScorm2004ApiBridge(
  initial: Partial<Scorm2004Cmi> = {},
  onCommit?: (cmi: Scorm2004Cmi) => void,
): Scorm2004ApiBridge {
  let state: Scorm2004Cmi = normalizeScorm2004Cmi(initial)
  let initialized = false
  let terminated = false
  let lastError = '0'

  const setError = (code: string) => {
    lastError = code
  }

  return {
    Initialize(parameter: string) {
      if (parameter !== '') {
        setError('201')
        return 'false'
      }
      if (terminated) {
        setError('104')
        return 'false'
      }
      if (initialized) {
        setError('103')
        return 'false'
      }
      initialized = true
      setError('0')
      return 'true'
    },
    Terminate(parameter: string) {
      if (parameter !== '') {
        setError('201')
        return 'false'
      }
      if (!initialized) {
        setError('112')
        return 'false'
      }
      const total =
        (parseIso8601DurationSeconds(state.total_time) ?? 0) +
        (parseIso8601DurationSeconds(state.session_time) ?? 0)
      state = normalizeScorm2004Cmi({ ...state, total_time: formatIso8601Duration(total) })
      onCommit?.({ ...state })
      terminated = true
      initialized = false
      setError('0')
      return 'true'
    },
    GetValue(element: string) {
      if (!initialized) {
        setError('122')
        return ''
      }
      setError('0')
      switch (element) {
        case 'cmi.completion_status':
          return state.completion_status
        case 'cmi.success_status':
          return state.success_status
        case 'cmi.score.scaled':
          return state.score_scaled === null ? '' : String(state.score_scaled)
        case 'cmi.score.raw':
          return state.score_raw === null ? '' : String(state.score_raw)
        case 'cmi.score.min':
          return state.score_min === null ? '' : String(state.score_min)
        case 'cmi.score.max':
          return state.score_max === null ? '' : String(state.score_max)
        case 'cmi.progress_measure':
          return state.progress_measure === null ? '' : String(state.progress_measure)
        case 'cmi.session_time':
          return state.session_time
        case 'cmi.total_time':
          return state.total_time
        case 'cmi.location':
          return state.location
        case 'cmi.suspend_data':
          return state.suspend_data
        case 'cmi.exit':
          return state.exit
        default:
          setError('401')
          return ''
      }
    },
    SetValue(element: string, value: string) {
      if (!initialized) {
        setError('132')
        return 'false'
      }
      setError('0')
      if (element === 'cmi.total_time') {
        setError('404')
        return 'false'
      }
      const next: Partial<Scorm2004Cmi> = { ...state }
      if (element === 'cmi.completion_status') {
        const allowed = ['completed', 'incomplete', 'not attempted', 'not_attempted', 'unknown']
        if (!allowed.includes(value.trim())) {
          setError('406')
          return 'false'
        }
        next.completion_status = parseCompletionStatus(value)
      } else if (element === 'cmi.success_status') {
        if (!['passed', 'failed', 'unknown'].includes(value.trim())) {
          setError('406')
          return 'false'
        }
        next.success_status = parseSuccessStatus(value)
      } else if (element === 'cmi.score.scaled' || element === 'cmi.progress_measure') {
        const parsed = Number(value)
        const min = element === 'cmi.score.scaled' ? -1 : 0
        if (!value.trim() || !Number.isFinite(parsed)) {
          setError('406')
          return 'false'
        }
        if (parsed < min || parsed > 1) {
          setError('407')
          return 'false'
        }
        if (element === 'cmi.score.scaled') next.score_scaled = parsed
        else next.progress_measure = parsed
      } else if (element === 'cmi.score.raw' || element === 'cmi.score.min' || element === 'cmi.score.max') {
        const parsed = Number(value)
        if (!value.trim() || !Number.isFinite(parsed)) {
          setError('406')
          return 'false'
        }
        if (element === 'cmi.score.raw') next.score_raw = parsed
        else if (element === 'cmi.score.min') next.score_min = parsed
        else next.score_max = parsed
      } else if (element === 'cmi.session_time') {
        if (parseIso8601DurationSeconds(value) === null) {
          setError('406')
          return 'false'
        }
        next.session_time = value
      } else if (element === 'cmi.location') {
        if ([...value].length > SCORM_2004_MAX_LOCATION_CHARS) {
          setError('407')
          return 'false'
        }
        next.location = value
      } else if (element === 'cmi.suspend_data') {
        if (new TextEncoder().encode(value).length > SCORM_2004_MAX_SUSPEND_DATA_BYTES) {
          setError('407')
          return 'false'
        }
        next.suspend_data = value
      } else if (element === 'cmi.exit') {
        if (!['', 'time-out', 'suspend', 'logout', 'normal'].includes(value)) {
          setError('406')
          return 'false'
        }
        next.exit = parseScorm2004Exit(value)
      } else {
        setError('401')
        return 'false'
      }
      state = normalizeScorm2004Cmi(next)
      return 'true'
    },
    Commit(parameter: string) {
      if (parameter !== '') {
        setError('201')
        return 'false'
      }
      if (!initialized) {
        setError('142')
        return 'false'
      }
      setError('0')
      onCommit?.({ ...state })
      return 'true'
    },
    GetLastError: () => lastError,
    GetErrorString: (code: string) => SCORM_2004_ERRORS[code] ?? 'General Exception',
    GetDiagnostic: (code: string) => SCORM_2004_ERRORS[code || lastError] ?? 'General Exception',
  }
}

export type Cmi5MoveOn =
  | 'passed'
  | 'completed'
  | 'completed_and_passed'
  | 'completed_or_passed'
  | 'not_applicable'

export const cmi5MoveOnLabels: Readonly<Record<Cmi5MoveOn, string>> = {
  passed: 'Bestanden',
  completed: 'Abgeschlossen',
  completed_and_passed: 'Abgeschlossen & bestanden',
  completed_or_passed: 'Abgeschlossen oder bestanden',
  not_applicable: 'Ohne Abschlussbedingung',
}

export interface Cmi5StatementPayload {
  id?: string
  actor_id: string
  verb_iri: string
  activity_id: string
  registration: string
  score_scaled?: number | null
  success?: boolean | null
  completion?: boolean | null
  duration?: string | null
  timestamp?: string | null
}

export interface PortalApiRequestOptions {
  baseUrl: string
  accessToken: string
  signal?: AbortSignal
  fetchImpl?: typeof fetch
}

export function buildLmsApiUrl(baseUrl: string, path: string): URL {
  const endpoint = new URL(baseUrl)
  const local = ['localhost', '127.0.0.1', '[::1]'].includes(endpoint.hostname)
  if (
    endpoint.username ||
    endpoint.password ||
    (endpoint.protocol !== 'https:' && !(local && endpoint.protocol === 'http:'))
  ) {
    throw new Error('LMS_API_ENDPOINT_INVALID')
  }
  const clean = path.replace(/^\/+/, '')
  endpoint.pathname = `${endpoint.pathname.replace(/\/+$/, '')}/functions/v1/portal-api/v1/${clean}`
  return endpoint
}

export interface Cmi5StatementOptions {
  moveOn?: Cmi5MoveOn
  masteryScore?: number | null
}

export async function sendCmi5Statement(
  opts: PortalApiRequestOptions,
  payload: Cmi5StatementPayload,
  options: Cmi5StatementOptions = {},
): Promise<Response> {
  const url = buildLmsApiUrl(opts.baseUrl, 'cmi5_statements')
  const impl = opts.fetchImpl ?? fetch
  const body: {
    statement: Cmi5StatementPayload
    move_on: Cmi5MoveOn
    mastery_score?: number | null
  } = {
    statement: payload,
    move_on: options.moveOn ?? 'completed',
  }
  if (options.masteryScore !== undefined) {
    body.mastery_score = options.masteryScore
  }
  const response = await impl(url.toString(), {
    method: 'POST',
    headers: {
      Authorization: `Bearer ${opts.accessToken}`,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(body),
    signal: opts.signal,
  })
  recordResponseRequestId(response)
  return response
}

export async function fetchLessonProgress(
  opts: PortalApiRequestOptions,
  params: { courseRunId: string; lessonId: string },
): Promise<LessonProgressSummary | null> {
  const url = buildLmsApiUrl(opts.baseUrl, 'lesson_progress')
  url.searchParams.set('course_run_id', params.courseRunId)
  url.searchParams.set('lesson_id', params.lessonId)
  const impl = opts.fetchImpl ?? fetch
  const response = await impl(url.toString(), {
    method: 'GET',
    headers: { Authorization: `Bearer ${opts.accessToken}` },
    signal: opts.signal,
  })
  if (response.status === 404) return null
  if (!response.ok) {
    recordResponseRequestId(response)
    throw new Error(`LESSON_PROGRESS_FETCH_${response.status}`)
  }
  const body = (await response.json()) as Partial<LessonProgressInput> & {
    items?: Array<Partial<LessonProgressInput> & { auto_completed?: boolean }>
  }
  if (Array.isArray(body.items)) {
    const first = body.items[0]
    if (!first) return null
    return evaluateLessonProgress({
      course_run_id: first.course_run_id ?? params.courseRunId,
      lesson_id: first.lesson_id ?? params.lessonId,
      position_secs: first.position_secs ?? 0,
      duration_secs: first.duration_secs ?? 0,
      completed: first.completed ?? first.auto_completed,
      playback_rate_hundredths: first.playback_rate_hundredths,
    })
  }
  return evaluateLessonProgress({
    course_run_id: body.course_run_id ?? params.courseRunId,
    lesson_id: body.lesson_id ?? params.lessonId,
    position_secs: body.position_secs ?? 0,
    duration_secs: body.duration_secs ?? 0,
    completed: body.completed,
    playback_rate_hundredths: body.playback_rate_hundredths,
  })
}

export async function saveLessonProgress(
  opts: PortalApiRequestOptions,
  input: LessonProgressInput,
): Promise<LessonProgressSummary> {
  const evaluated = evaluateLessonProgress(input)
  const payload = {
    course_run_id: evaluated.course_run_id,
    lesson_id: evaluated.lesson_id,
    position_secs: evaluated.position_secs,
    duration_secs: evaluated.duration_secs,
    completed: Boolean(input.completed),
    playback_rate_hundredths: evaluated.playback_rate_hundredths,
  }
  const url = buildLmsApiUrl(opts.baseUrl, 'lesson_progress')
  const impl = opts.fetchImpl ?? fetch
  const response = await impl(url.toString(), {
    method: 'POST',
    headers: {
      Authorization: `Bearer ${opts.accessToken}`,
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(payload),
    signal: opts.signal,
  })
  if (!response.ok) {
    recordResponseRequestId(response)
    throw new Error(`LESSON_PROGRESS_SAVE_${response.status}`)
  }
  return evaluated
}

export function validateSafeVideoUrl(raw: string): string | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  if (
    [...trimmed].some((ch) => {
      const code = ch.charCodeAt(0)
      return code <= 0x1f || code === 0x7f || /\s/.test(ch) || ch === '\\'
    })
  ) {
    return null
  }
  const lower = trimmed.toLowerCase()
  if (lower.includes('%2e%2e') || lower.includes('%5c')) return null
  if (trimmed.startsWith('/')) {
    if (trimmed.startsWith('//')) return null
    const pathOnly = trimmed.split(/[?#]/, 1)[0] ?? ''
    if (pathOnly.split('/').some((seg) => seg === '..')) return null
    return trimmed
  }
  try {
    const parsed = new URL(trimmed)
    if (parsed.username || parsed.password) return null
    if (parsed.pathname.split('/').some((seg) => seg === '..')) return null
    const localHost = ['localhost', '127.0.0.1', '[::1]'].includes(parsed.hostname)
    if (parsed.protocol === 'https:' || (localHost && parsed.protocol === 'http:')) {
      return parsed.href
    }
    return null
  } catch {
    return null
  }
}

export interface CohortQaReply {
  id: string
  author: string
  isInstructor: boolean
  body: string
  createdAt: string
}

export interface CohortQaQuestion {
  id: string
  author: string
  title: string
  body: string
  createdAt: string
  votes: number
  votedByMe: boolean
  replies: CohortQaReply[]
}

export type CohortQaFilter = 'all' | 'open' | 'answered'
export type CohortQaSort = 'recent' | 'votes' | 'unanswered'

export function filterAndSortQa(
  questions: readonly CohortQaQuestion[],
  query: string,
  filter: CohortQaFilter,
  sort: CohortQaSort,
): CohortQaQuestion[] {
  const needle = query.trim().toLowerCase()
  const filtered = questions.filter((item) => {
    if (filter === 'open' && item.replies.length > 0) return false
    if (filter === 'answered' && item.replies.length === 0) return false
    if (!needle) return true
    return (
      item.title.toLowerCase().includes(needle) ||
      item.body.toLowerCase().includes(needle) ||
      item.author.toLowerCase().includes(needle) ||
      item.replies.some((reply) => reply.body.toLowerCase().includes(needle))
    )
  })
  return [...filtered].sort((a, b) => {
    if (sort === 'votes') {
      return b.votes - a.votes || b.createdAt.localeCompare(a.createdAt)
    }
    if (sort === 'unanswered') {
      const aOpen = a.replies.length === 0 ? 0 : 1
      const bOpen = b.replies.length === 0 ? 0 : 1
      return aOpen - bOpen || b.createdAt.localeCompare(a.createdAt)
    }
    return b.createdAt.localeCompare(a.createdAt)
  })
}

export function toggleQaUpvote(questions: readonly CohortQaQuestion[], id: string): CohortQaQuestion[] {
  return questions.map((item) => {
    if (item.id !== id) return item
    const votedByMe = !item.votedByMe
    const votes = Math.max(0, item.votes + (votedByMe ? 1 : -1))
    return { ...item, votedByMe, votes }
  })
}

export function qaStorageKey(courseRunId: string, userId: string): string {
  return `luminovia.qa:${courseRunId}:${userId}`
}

export function createLocalQaStore(courseRunId: string, userId: string) {
  const key = qaStorageKey(courseRunId, userId)
  return {
    load(): CohortQaQuestion[] {
      if (!courseRunId || !userId) return []
      const raw = readStorageJson<unknown>(key, 'session')
      return Array.isArray(raw) ? (raw as CohortQaQuestion[]) : []
    },
    save(items: readonly CohortQaQuestion[]): void {
      if (!courseRunId || !userId) return
      writeStorageJson(key, items, 'session')
    },
    clear(): void {
      if (!courseRunId || !userId) return
      removeStorage(key, 'session')
    },
  }
}

export interface LearningProgramSummary {
  id: string
  title: string
  description?: string
  courseCount: number
  completedCourses: number
  estimatedHours?: number
  archived?: boolean
}

export interface ProgramProgressStats {
  totalPrograms: number
  activePrograms: number
  completedPrograms: number
  totalCourses: number
  completedCourses: number
  overallPercent: number
}

export function computeProgramProgress(programs: readonly LearningProgramSummary[]): ProgramProgressStats {
  let activePrograms = 0
  let completedPrograms = 0
  let totalCourses = 0
  let completedCourses = 0
  for (const program of programs) {
    if (program.archived) continue
    activePrograms++
    const total = Math.max(0, Math.floor(program.courseCount))
    const done = Math.max(0, Math.min(total, Math.floor(program.completedCourses)))
    totalCourses += total
    completedCourses += done
    if (total > 0 && done >= total) completedPrograms++
  }
  const overallPercent =
    totalCourses === 0 ? 0 : Math.min(100, Math.floor((completedCourses * 100) / totalCourses))
  return {
    totalPrograms: programs.length,
    activePrograms,
    completedPrograms,
    totalCourses,
    completedCourses,
    overallPercent,
  }
}
