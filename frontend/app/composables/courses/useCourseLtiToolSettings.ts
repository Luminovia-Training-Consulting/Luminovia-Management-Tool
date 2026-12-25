import { computed, onScopeDispose, reactive, ref, watch } from 'vue'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import type { LtiAgsGradeLineItem, LtiTool, XapiStatementsResult } from '~/lib/lti'

export const LTI_XAPI_PRESETS = [
  { label: '24 Std.', hours: 24 },
  { label: '7 Tage', hours: 24 * 7 },
  { label: '30 Tage', hours: 24 * 30 },
] as const

function toLocalDatetimeInput(date: Date): string {
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`
}

function statementText(statement: unknown): {
  id: string
  timestamp: string
  actor: string
  verb: string
  object: string
} {
  if (!statement || typeof statement !== 'object') {
    return { id: '', timestamp: '', actor: '', verb: '', object: '' }
  }
  const s = statement as Record<string, unknown>
  const actorObj = s.actor && typeof s.actor === 'object' ? (s.actor as Record<string, unknown>) : null
  const verbObj = s.verb && typeof s.verb === 'object' ? (s.verb as Record<string, unknown>) : null
  const verbDisplay =
    verbObj?.display && typeof verbObj.display === 'object'
      ? (verbObj.display as Record<string, unknown>)
      : null
  const obj = s.object && typeof s.object === 'object' ? (s.object as Record<string, unknown>) : null
  const def =
    obj?.definition && typeof obj.definition === 'object' ? (obj.definition as Record<string, unknown>) : null
  const defName = def?.name && typeof def.name === 'object' ? (def.name as Record<string, unknown>) : null
  const actor = String(
    actorObj?.name ??
      actorObj?.mbox ??
      (actorObj?.account && typeof actorObj.account === 'object'
        ? (actorObj.account as Record<string, unknown>).name
        : '') ??
      '',
  )
  const verb = String(verbDisplay?.de ?? verbDisplay?.en ?? verbDisplay?.['en-US'] ?? verbObj?.id ?? '')
  const objectLabel = String(defName?.de ?? defName?.en ?? defName?.['en-US'] ?? obj?.id ?? '')
  return {
    id: typeof s.id === 'string' ? s.id : '',
    timestamp: typeof s.timestamp === 'string' ? s.timestamp : '',
    actor,
    verb,
    object: objectLabel,
  }
}

function isValidRsaPublicJwk(candidate: unknown): candidate is JsonWebKey {
  if (!candidate || typeof candidate !== 'object' || Array.isArray(candidate)) return false
  const record = candidate as Record<string, unknown>
  if (record.kty !== 'RSA') return false
  if (typeof record.kid !== 'string' || !record.kid.trim()) return false
  if (typeof record.n !== 'string' || !record.n.trim()) return false
  if (typeof record.e !== 'string' || !record.e.trim()) return false
  if ('alg' in record && record.alg === null) return false
  if ('use' in record && record.use === null) return false
  if ('d' in record && record.d !== undefined) return false
  return true
}

export function useCourseLtiToolSettings(options: {
  tools: () => LtiTool[]
  gradesByTool: () => Record<string, LtiAgsGradeLineItem[] | undefined> | undefined
  xapiStatements: () => XapiStatementsResult | undefined
  onSaveAdvantage: (payload: { tool: LtiTool; publicKey: JsonWebKey | null; nrps: boolean }) => void
  onSaveDeepLink: (payload: { tool: LtiTool; selectorUri: string | null }) => void
  onLoadXapiStatements: (payload: { from: string; until: string }) => void
}) {
  const copiedKey = ref('')
  const jwkDrafts = reactive<Record<string, string>>({})
  const nrpsDrafts = reactive<Record<string, boolean>>({})
  const deepLinkDrafts = reactive<Record<string, string>>({})
  const localErrors = reactive<Record<string, string>>({})
  const syncedVersions = new Map<string, number>()
  const xapiFrom = ref(toLocalDatetimeInput(new Date(Date.now() - 7 * 86_400_000)))
  const xapiUntil = ref(toLocalDatetimeInput(new Date()))
  const xapiError = ref('')
  const xapiFilter = ref('')
  let copyTimer: ReturnType<typeof setTimeout> | undefined

  onScopeDispose(() => {
    clearTimeout(copyTimer)
  })

  function applyXapiPreset(hours: number) {
    const now = new Date()
    xapiUntil.value = toLocalDatetimeInput(now)
    xapiFrom.value = toLocalDatetimeInput(new Date(now.getTime() - hours * 3_600_000))
    xapiError.value = ''
  }

  const filteredXapiStatements = computed(() => {
    const list = options.xapiStatements()?.statements ?? []
    const term = xapiFilter.value.trim().toLocaleLowerCase('de')
    if (!term) return list
    return list.filter((item) => {
      const meta = statementText(item)
      return [meta.actor, meta.verb, meta.object, meta.id].some((field) =>
        field.toLocaleLowerCase('de').includes(term),
      )
    })
  })

  const filteredXapiPreview = computed<XapiStatementsResult | undefined>(() => {
    const current = options.xapiStatements()
    if (!current) return undefined
    return {
      ...current,
      statements: filteredXapiStatements.value,
    }
  })

  function exportXapiJson() {
    if (!filteredXapiPreview.value) return
    saveBlob(
      new Blob([JSON.stringify(filteredXapiPreview.value, null, 2)], {
        type: 'application/json;charset=utf-8',
      }),
      'luminovia-xapi-statements.json',
    )
  }

  function exportXapiCsv() {
    if (!filteredXapiStatements.value.length) return
    downloadCsv(
      'luminovia-xapi-statements.csv',
      ['ID', 'Zeitstempel', 'Akteur', 'Verb', 'Objekt'],
      filteredXapiStatements.value.map((item) => {
        const meta = statementText(item)
        return [meta.id, meta.timestamp, meta.actor, meta.verb, meta.object]
      }),
    )
  }

  function exportAgsCsv(tool: LtiTool) {
    const items = options.gradesByTool()?.[tool.id] ?? []
    if (!items.length) return
    const rows: (string | number | null)[][] = []
    for (const item of items) {
      if (!item.results.length) {
        rows.push([item.label, item.maximum, item.graded, '', '', '', ''])
        continue
      }
      for (const res of item.results) {
        rows.push([
          item.label,
          item.maximum,
          item.graded,
          res.name,
          res.score,
          res.grading_progress,
          res.comment,
        ])
      }
    }
    downloadCsv(
      `luminovia-ags-${tool.id.slice(0, 8)}.csv`,
      ['Eintrag', 'Maximalpunkte', 'Bewertet', 'Teilnehmende:r', 'Punkte', 'Fortschritt', 'Kommentar'],
      rows,
    )
  }

  watch(
    options.tools,
    (list) => {
      const activeIds = new Set(list.map((tool) => tool.id))
      for (const id of [...syncedVersions.keys()]) {
        if (!activeIds.has(id)) {
          syncedVersions.delete(id)
          delete jwkDrafts[id]
          delete nrpsDrafts[id]
          delete deepLinkDrafts[id]
          delete localErrors[id]
        }
      }
      for (const tool of list) {
        if (syncedVersions.get(tool.id) !== tool.version) {
          jwkDrafts[tool.id] = tool.tool_public_key ? JSON.stringify(tool.tool_public_key, null, 2) : ''
          nrpsDrafts[tool.id] = Boolean(tool.nrps_enabled)
          deepLinkDrafts[tool.id] = tool.deep_link_uri ?? ''
          localErrors[tool.id] = ''
          syncedVersions.set(tool.id, tool.version)
        }
      }
    },
    { immediate: true },
  )

  async function copyText(key: string, value: string | undefined) {
    if (!value) return
    try {
      await navigator.clipboard.writeText(value)
      copiedKey.value = key
      clearTimeout(copyTimer)
      copyTimer = setTimeout(() => {
        if (copiedKey.value === key) copiedKey.value = ''
      }, 2000)
    } catch {
      copiedKey.value = ''
    }
  }

  function submitAdvantage(tool: LtiTool) {
    localErrors[tool.id] = ''
    const raw = (jwkDrafts[tool.id] ?? '').trim()
    let parsedKey: JsonWebKey | null = null
    if (raw) {
      if (raw.length > 4096) {
        localErrors[tool.id] = 'Öffentlicher RSA-JWK ist zu lang (max. 4.096 Zeichen).'
        return
      }
      try {
        const candidate: unknown = JSON.parse(raw)
        if (!isValidRsaPublicJwk(candidate)) {
          throw new Error('invalid')
        }
        parsedKey = candidate
      } catch {
        localErrors[tool.id] =
          'Bitte einen gültigen öffentlichen RSA-JWK (JSON mit kty: "RSA", kid, n, e und ohne privaten Schlüssel d) angeben.'
        return
      }
    }
    options.onSaveAdvantage({
      tool,
      publicKey: parsedKey,
      nrps: Boolean(nrpsDrafts[tool.id]),
    })
  }

  function submitDeepLink(tool: LtiTool) {
    localErrors[tool.id] = ''
    const raw = (deepLinkDrafts[tool.id] ?? '').trim()
    if (raw) {
      try {
        const url = new URL(raw)
        if (url.protocol !== 'https:') throw new Error('https')
      } catch {
        localErrors[tool.id] = 'Deep-Linking-URL muss eine gültige HTTPS-Adresse sein.'
        return
      }
    }
    options.onSaveDeepLink({ tool, selectorUri: raw || null })
  }

  function submitXapiWindow() {
    xapiError.value = ''
    const fromDate = new Date(xapiFrom.value)
    const untilDate = new Date(xapiUntil.value)
    if (
      Number.isNaN(fromDate.getTime()) ||
      Number.isNaN(untilDate.getTime()) ||
      untilDate.getTime() <= fromDate.getTime()
    ) {
      xapiError.value = 'Bitte einen gültigen Zeitraum angeben (Ende nach Beginn).'
      return
    }
    options.onLoadXapiStatements({ from: fromDate.toISOString(), until: untilDate.toISOString() })
  }

  return {
    copiedKey,
    jwkDrafts,
    nrpsDrafts,
    deepLinkDrafts,
    localErrors,
    xapiFrom,
    xapiUntil,
    xapiError,
    xapiFilter,
    applyXapiPreset,
    filteredXapiStatements,
    filteredXapiPreview,
    exportXapiJson,
    exportXapiCsv,
    exportAgsCsv,
    copyText,
    submitAdvantage,
    submitDeepLink,
    submitXapiWindow,
  }
}
