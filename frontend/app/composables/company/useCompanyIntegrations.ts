import { useRuntimeConfig } from '#app'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import type { ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import type { CompanyContext } from '~/lib/company-directory'
import {
  classifyIntegrationError,
  INTEGRATION_SCOPE_LABELS,
  issueIntegrationKey,
  issueScopedIntegrationKey,
  listCompanyWebhooks,
  listIntegrationKeys,
  revokeCompanyWebhook,
  revokeIntegrationKey,
  subscribeAccountingWebhook,
  subscribeCourseWebhook,
  webhookDestinationSchema,
  type CompanyWebhook,
  type IntegrationKey,
  type IntegrationScope,
} from '~/lib/company-integrations'
import { ComplianceApiError, replayWebhookDlq } from '~/lib/compliance-security'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { formatDateTimeDe } from '~/lib/format-cache'
import { abortSignalAny } from '~/lib/abort-signal'

export interface RevealedIntegrationSecret {
  kind: 'api_key' | 'webhook_secret'
  label: string
  value: string
}

export type KeyFilterMode = 'all' | 'active' | 'revoked'
export type HookFilterMode = 'all' | 'active' | 'inactive'
export type DeliveryStatusFilter = 'all' | 'delivered' | 'failed' | 'pending'
export type HookSubscriptionType = 'course' | 'course_premium' | 'accounting'

function integrationErrorMessage(kind: ReturnType<typeof classifyIntegrationError>): string {
  switch (kind) {
    case 'denied':
      return 'Keine Berechtigung für diese Integrationsaktion.'
    case 'conflict':
      return 'Der Eintrag wurde inzwischen geändert oder existiert bereits. Bitte aktualisiere die Ansicht.'
    case 'invalid':
      return 'Bitte prüfe deine Eingaben (Bezeichnung 1–120 Zeichen, Ablaufdatum max. 180 Tage, Zielalias nur Kleinbuchstaben, Ziffern und Bindestrich).'
    default:
      return 'Aktion konnte nicht bestätigt werden. Bitte prüfe den aktuellen Stand.'
  }
}

/** Manages API keys, signed webhooks, filters, bulk revocations, exports, and one-time secret state. */
export function useCompanyIntegrations(options: { ctx: () => CompanyContext; companyId: () => string }) {
  const runtimeConfig = useRuntimeConfig().public
  const controller = new AbortController()
  let copiedSnippetTimer: ReturnType<typeof setTimeout> | undefined
  onScopeDispose(() => {
    controller.abort()
    clearTimeout(copiedSnippetTimer)
  })
  const scopedCtx = (): CompanyContext => {
    const ctx = options.ctx()
    return { ...ctx, signal: abortSignalAny([controller.signal, ctx.signal]) }
  }

  const keys = shallowRef<IntegrationKey[]>([])
  const webhooks = shallowRef<CompanyWebhook[]>([])
  const loading = ref(false)
  const failure = ref<'unavailable' | 'denied'>()
  const webhooksDenied = ref(false)
  const busy = ref(false)
  const error = ref('')
  const notice = ref('')

  // Filter & bulk revoke
  const keySearch = ref('')
  const keyFilter = ref<KeyFilterMode>('all')
  const selectedKeyIds = shallowRef<ReadonlySet<string>>(new Set())
  const confirmingBulkRevoke = ref(false)
  const hookSearch = ref('')
  const hookFilter = ref<HookFilterMode>('all')
  const selectedHookIds = shallowRef<ReadonlySet<string>>(new Set())
  const confirmingBulkRevokeHooks = ref(false)
  const deliveryStatusFilter = ref<DeliveryStatusFilter>('all')

  // One-time revealed secret card
  const revealedSecret = shallowRef<RevealedIntegrationSecret>()
  const lastIssuedScope = ref<IntegrationScope>()
  const copied = ref(false)
  const copiedSnippet = ref('')

  // Key form
  const keyLabel = ref('')
  const keyScope = ref<IntegrationScope>('courses.read')
  const keyExpiryDate = ref('')
  const rotatingKey = shallowRef<IntegrationKey>()

  // Webhook form
  const hookType = ref<HookSubscriptionType>('course')
  const hookKeyId = ref('')
  const hookDestination = ref('')

  // Confirmation dialogs
  const confirmingRevokeKey = shallowRef<IntegrationKey>()
  const confirmingRevokeHook = shallowRef<CompanyWebhook>()

  const activeKeys = computed(() => keys.value.filter((item) => !item.revoked_at))
  const revokedKeys = computed(() => keys.value.filter((item) => Boolean(item.revoked_at)))
  const filteredKeys = computed(() => {
    const term = keySearch.value.trim().toLocaleLowerCase('de')
    return keys.value.filter((item) => {
      if (keyFilter.value === 'active' && item.revoked_at) return false
      if (keyFilter.value === 'revoked' && !item.revoked_at) return false
      if (!term) return true
      return [item.label, item.scope, item.id].some((val) => val.toLocaleLowerCase('de').includes(term))
    })
  })
  const keyFilterChoices = computed<ToggleGroupChoice[]>(() => [
    { value: 'all', label: `Alle (${keys.value.length})` },
    { value: 'active', label: `Aktiv (${activeKeys.value.length})` },
    { value: 'revoked', label: `Widerrufen (${revokedKeys.value.length})` },
  ])
  const activeFilteredKeys = computed(() => filteredKeys.value.filter((item) => !item.revoked_at))
  const selectedActiveKeys = computed(() =>
    activeFilteredKeys.value.filter((item) => selectedKeyIds.value.has(item.id)),
  )
  const allActiveSelected = computed(
    () =>
      activeFilteredKeys.value.length > 0 &&
      activeFilteredKeys.value.every((item) => selectedKeyIds.value.has(item.id)),
  )

  const activeHooks = computed(() => webhooks.value.filter((item) => item.active))
  const inactiveHooks = computed(() => webhooks.value.filter((item) => !item.active))
  const filteredHooks = computed(() => {
    const term = hookSearch.value.trim().toLocaleLowerCase('de')
    return webhooks.value.filter((hook) => {
      if (hookFilter.value === 'active' && !hook.active) return false
      if (hookFilter.value === 'inactive' && hook.active) return false
      if (!term) return true
      return [hook.destination, hook.integration_label, hook.id].some((val) =>
        val.toLocaleLowerCase('de').includes(term),
      )
    })
  })
  const hookFilterChoices = computed<ToggleGroupChoice[]>(() => [
    { value: 'all', label: `Alle (${webhooks.value.length})` },
    { value: 'active', label: `Aktiv (${activeHooks.value.length})` },
    { value: 'inactive', label: `Inaktiv (${inactiveHooks.value.length})` },
  ])
  const activeFilteredHooks = computed(() => filteredHooks.value.filter((hook) => hook.active))
  const selectedActiveHooks = computed(() =>
    activeFilteredHooks.value.filter((hook) => selectedHookIds.value.has(hook.id)),
  )
  const allActiveHooksSelected = computed(
    () =>
      activeFilteredHooks.value.length > 0 &&
      activeFilteredHooks.value.every((hook) => selectedHookIds.value.has(hook.id)),
  )
  const eligibleWebhookKeys = computed(() =>
    activeKeys.value.filter((item) => item.scope === 'courses.read' && item.webhook_eligible !== false),
  )

  const today = computed(() => new Date().toISOString().slice(0, 10))
  const maxExpiryDate = computed(() => {
    const max = new Date(Date.now() + 179 * 24 * 60 * 60 * 1000)
    return max.toISOString().slice(0, 10)
  })

  const snippetScope = computed<IntegrationScope>(() =>
    revealedSecret.value?.kind === 'api_key' && lastIssuedScope.value
      ? lastIssuedScope.value
      : keyScope.value,
  )

  const curlSnippet = computed(() => {
    const origin = typeof window !== 'undefined' ? window.location.origin : 'https://PORTAL_HOST'
    const keyPlaceholder =
      revealedSecret.value?.kind === 'api_key' ? revealedSecret.value.value : '$LUMINOVIA_API_KEY'
    if (snippetScope.value === 'reports.read') {
      return `curl -sS -H "Authorization: Bearer ${keyPlaceholder}" "${origin}/backend/functions/v1/company-integration/participation?course_id=<COURSE_UUID>"`
    }
    if (snippetScope.value === 'enrolments.write') {
      return `curl -sS -X POST -H "Authorization: Bearer ${keyPlaceholder}" -H "Content-Type: application/json" -d '{"course_id":"<COURSE_UUID>","participant_id":"<LUMINOVIA_USER_ID>"}' "${origin}/backend/functions/v1/company-integration/enrolments"`
    }
    return `curl -sS -H "Authorization: Bearer ${keyPlaceholder}" "${origin}/backend/functions/v1/company-integration?limit=25"`
  })

  const hmacSnippet = computed(() => {
    const secretValue =
      revealedSecret.value?.kind === 'webhook_secret'
        ? revealedSecret.value.value
        : 'process.env.LUMINOVIA_WEBHOOK_SECRET'
    const secretExpr = revealedSecret.value?.kind === 'webhook_secret' ? `'${secretValue}'` : secretValue
    return [
      `import { createHmac, timingSafeEqual } from 'node:crypto'`,
      `// Headers: X-Luminovia-Event-Id, X-Luminovia-Timestamp, X-Luminovia-Signature (v1=<hex>)`,
      `export function verifyWebhook(rawBody, timestamp, signatureHeader, secretHex = ${secretExpr}) {`,
      `  const expected = 'v1=' + createHmac('sha256', Buffer.from(secretHex, 'hex'))`,
      `    .update(\`\${timestamp}.\${rawBody}\`).digest('hex')`,
      `  const a = Buffer.from(expected), b = Buffer.from(signatureHeader ?? '')`,
      `  return a.length === b.length && timingSafeEqual(a, b)`,
      `}`,
    ].join('\n')
  })

  const exportKeyTargets = computed(() =>
    selectedActiveKeys.value.length ? selectedActiveKeys.value : filteredKeys.value,
  )
  const exportHookTargets = computed(() =>
    selectedActiveHooks.value.length ? selectedActiveHooks.value : filteredHooks.value,
  )

  watch([keyFilter, keySearch], () => {
    const valid = new Set(activeFilteredKeys.value.map((item) => item.id))
    const next = new Set([...selectedKeyIds.value].filter((id) => valid.has(id)))
    if (next.size !== selectedKeyIds.value.size) selectedKeyIds.value = next
  })

  watch([hookFilter, hookSearch], () => {
    const valid = new Set(activeFilteredHooks.value.map((hook) => hook.id))
    const next = new Set([...selectedHookIds.value].filter((id) => valid.has(id)))
    if (next.size !== selectedHookIds.value.size) selectedHookIds.value = next
  })

  function syncHookKeyId() {
    if (!eligibleWebhookKeys.value.some((item) => item.id === hookKeyId.value)) {
      hookKeyId.value = eligibleWebhookKeys.value[0]?.id ?? ''
    }
  }

  function onDeliveryFilterChange(value: unknown) {
    if (value === 'all' || value === 'delivered' || value === 'failed' || value === 'pending') {
      deliveryStatusFilter.value = value
    }
  }

  function onKeyFilterChange(value: unknown) {
    if (value === 'all' || value === 'active' || value === 'revoked') keyFilter.value = value
  }

  function onHookFilterChange(value: unknown) {
    if (value === 'all' || value === 'active' || value === 'inactive') hookFilter.value = value
  }

  function onKeyScopeChange(value: unknown) {
    if (typeof value === 'string' && value in INTEGRATION_SCOPE_LABELS) {
      keyScope.value = value as IntegrationScope
    }
  }

  function onHookTypeChange(value: unknown) {
    if (value === 'course' || value === 'course_premium' || value === 'accounting') {
      hookType.value = value
    }
  }

  function setKeySelected(id: string, selected: boolean) {
    const next = new Set(selectedKeyIds.value)
    if (selected) next.add(id)
    else next.delete(id)
    selectedKeyIds.value = next
  }

  function selectAllActiveKeys() {
    selectedKeyIds.value = new Set(activeFilteredKeys.value.map((item) => item.id))
  }

  function clearKeySelection() {
    selectedKeyIds.value = new Set()
  }

  function setHookSelected(id: string, selected: boolean) {
    const next = new Set(selectedHookIds.value)
    if (selected) next.add(id)
    else next.delete(id)
    selectedHookIds.value = next
  }

  function selectAllActiveHooks() {
    selectedHookIds.value = new Set(activeFilteredHooks.value.map((hook) => hook.id))
  }

  function clearHookSelection() {
    selectedHookIds.value = new Set()
  }

  function exportKeysCsv() {
    const targets = exportKeyTargets.value
    if (!targets.length) return
    downloadCsv(
      'luminovia-api-schluessel.csv',
      [
        'ID',
        'Bezeichnung',
        'Umfang',
        'Status',
        'Webhook-fähig',
        'Erstellt',
        'Gültig bis',
        'Zuletzt genutzt',
        'Version',
      ],
      targets.map((item) => [
        item.id,
        item.label,
        item.scope,
        item.revoked_at ? 'Widerrufen' : 'Aktiv',
        item.webhook_eligible ? 'Ja' : 'Nein',
        formatDateTimeDe(item.created_at),
        item.expires_at ? formatDateTimeDe(item.expires_at) : 'Unbefristet',
        item.last_used_at ? formatDateTimeDe(item.last_used_at) : '',
        item.version,
      ]),
    )
  }

  function exportWebhooksCsv() {
    const targets = exportHookTargets.value
    if (!targets.length) return
    downloadCsv(
      'luminovia-webhooks.csv',
      ['ID', 'Zielalias', 'Status', 'Buchhaltung', 'Premium', 'API-Schlüssel', 'Erstellt', 'Zustellungen'],
      targets.map((hook) => [
        hook.id,
        hook.destination,
        hook.active ? 'Aktiv' : 'Inaktiv',
        hook.accounting_events ? 'Ja' : 'Nein',
        hook.premium_events ? 'Ja' : 'Nein',
        hook.integration_label,
        formatDateTimeDe(hook.created_at),
        hook.deliveries.length,
      ]),
    )
  }

  function exportIntegrationsJson() {
    const hasSelection = selectedActiveKeys.value.length > 0 || selectedActiveHooks.value.length > 0
    const apiKeys = hasSelection ? selectedActiveKeys.value : filteredKeys.value
    const hooks = hasSelection ? selectedActiveHooks.value : filteredHooks.value
    if (!apiKeys.length && !hooks.length) return
    saveBlob(
      new Blob(
        [
          JSON.stringify(
            {
              company_id: options.companyId(),
              exported_at: new Date().toISOString(),
              api_keys: apiKeys,
              webhooks: hooks,
            },
            null,
            2,
          ),
        ],
        { type: 'application/json' },
      ),
      'luminovia-integrationen.json',
    )
  }

  async function copySnippet(kind: string, text: string) {
    try {
      await navigator.clipboard.writeText(text)
      copiedSnippet.value = kind
      clearTimeout(copiedSnippetTimer)
      copiedSnippetTimer = setTimeout(() => {
        if (copiedSnippet.value === kind) copiedSnippet.value = ''
      }, 2000)
    } catch {
      error.value = 'Kopieren nicht möglich. Bitte markiere und kopiere den Code manuell.'
    }
  }

  async function copySecret() {
    if (!revealedSecret.value) return
    try {
      await navigator.clipboard.writeText(revealedSecret.value.value)
      copied.value = true
    } catch {
      error.value = 'Kopieren nicht möglich. Bitte markiere und kopiere den Wert manuell.'
    }
  }

  async function load() {
    const ctx = scopedCtx()
    if (ctx.signal.aborted) return
    const organisationId = options.companyId()
    loading.value = true
    failure.value = undefined
    webhooksDenied.value = false
    try {
      const keyList = await listIntegrationKeys(ctx, organisationId)
      if (ctx.signal.aborted) return
      keys.value = keyList
      clearKeySelection()
      syncHookKeyId()
    } catch (cause) {
      if (!ctx.signal.aborted) {
        failure.value = classifyIntegrationError(cause) === 'denied' ? 'denied' : 'unavailable'
      }
      loading.value = false
      return
    }

    try {
      const hookList = await listCompanyWebhooks(ctx, organisationId)
      if (!ctx.signal.aborted) {
        webhooks.value = hookList
        clearHookSelection()
      }
    } catch (cause) {
      if (!ctx.signal.aborted) {
        if (classifyIntegrationError(cause) === 'denied') {
          webhooksDenied.value = true
          webhooks.value = []
        } else {
          error.value = integrationErrorMessage('unavailable')
        }
      }
    } finally {
      if (!ctx.signal.aborted) loading.value = false
    }
  }

  function startRotate(key: IntegrationKey) {
    rotatingKey.value = key
    keyLabel.value = key.label
    keyScope.value = key.scope
    keyExpiryDate.value = ''
    error.value = ''
    notice.value = ''
  }

  function cancelRotate() {
    rotatingKey.value = undefined
    keyLabel.value = ''
    keyScope.value = 'courses.read'
    keyExpiryDate.value = ''
  }

  function buildExpiryIso(): string | null {
    if (!keyExpiryDate.value) return null
    return new Date(`${keyExpiryDate.value}T23:59:59Z`).toISOString()
  }

  async function runBulkRevoke() {
    const targets = [...selectedActiveKeys.value]
    const ctx = scopedCtx()
    confirmingBulkRevoke.value = false
    if (!targets.length || busy.value || ctx.signal.aborted) return
    busy.value = true
    error.value = ''
    notice.value = ''
    let ok = 0
    let failedCount = 0
    try {
      for (const target of targets) {
        if (ctx.signal.aborted) return
        try {
          await revokeIntegrationKey(ctx, target.id, target.version)
          ok++
        } catch {
          failedCount++
        }
      }
      if (ctx.signal.aborted) return
      if (ok) notice.value = `${ok} API-Schlüssel widerrufen.`
      if (failedCount) error.value = `${failedCount} API-Schlüssel konnten nicht widerrufen werden.`
      await load()
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
  }

  async function runBulkRevokeHooks() {
    const targets = [...selectedActiveHooks.value]
    const ctx = scopedCtx()
    const organisationId = options.companyId()
    confirmingBulkRevokeHooks.value = false
    if (!targets.length || busy.value || ctx.signal.aborted) return
    busy.value = true
    error.value = ''
    notice.value = ''
    let ok = 0
    let failedCount = 0
    try {
      for (const hook of targets) {
        if (ctx.signal.aborted) return
        try {
          await revokeCompanyWebhook(ctx, organisationId, hook.id)
          ok++
        } catch {
          failedCount++
        }
      }
      if (ctx.signal.aborted) return
      if (ok) notice.value = `${ok} Webhook(s) widerrufen.`
      if (failedCount) error.value = `${failedCount} Webhook(s) konnten nicht widerrufen werden.`
      await load()
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
  }

  async function submitKey() {
    const ctx = scopedCtx()
    if (busy.value || ctx.signal.aborted) return
    const label = keyLabel.value.trim()
    if (!label || label.length > 120) {
      error.value = integrationErrorMessage('invalid')
      return
    }
    busy.value = true
    error.value = ''
    notice.value = ''
    revealedSecret.value = undefined
    copied.value = false
    try {
      const expiresAt = buildExpiryIso()
      const rotate = rotatingKey.value
      const issuedScope = keyScope.value
      const organisationId = options.companyId()
      const issued =
        issuedScope === 'courses.read'
          ? await issueIntegrationKey(ctx, {
              organisationId,
              label,
              expiresAt,
              rotateId: rotate?.id ?? null,
              expectedVersion: rotate?.version ?? null,
            })
          : await issueScopedIntegrationKey(ctx, {
              organisationId,
              label,
              scope: issuedScope,
              expiresAt,
              rotateId: rotate?.id ?? null,
              expectedVersion: rotate?.version ?? null,
            })
      if (ctx.signal.aborted) return
      lastIssuedScope.value = issuedScope
      revealedSecret.value = {
        kind: 'api_key',
        label,
        value: issued.credential,
      }
      notice.value = rotate ? 'API-Schlüssel rotiert.' : 'Neuer API-Schlüssel erstellt.'
      cancelRotate()
      await load()
    } catch (cause) {
      if (!ctx.signal.aborted) error.value = integrationErrorMessage(classifyIntegrationError(cause))
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
  }

  async function confirmRevokeKey() {
    const target = confirmingRevokeKey.value
    const ctx = scopedCtx()
    if (!target || busy.value || ctx.signal.aborted) return
    confirmingRevokeKey.value = undefined
    busy.value = true
    error.value = ''
    notice.value = ''
    try {
      await revokeIntegrationKey(ctx, target.id, target.version)
      if (ctx.signal.aborted) return
      notice.value = `API-Schlüssel „${target.label}“ widerrufen.`
      await load()
    } catch (cause) {
      if (!ctx.signal.aborted) error.value = integrationErrorMessage(classifyIntegrationError(cause))
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
  }

  async function submitWebhook() {
    const ctx = scopedCtx()
    if (busy.value || ctx.signal.aborted) return
    const parsedAlias = webhookDestinationSchema.safeParse(hookDestination.value)
    if (!parsedAlias.success || !hookKeyId.value) {
      error.value = integrationErrorMessage('invalid')
      return
    }
    busy.value = true
    error.value = ''
    notice.value = ''
    revealedSecret.value = undefined
    copied.value = false
    try {
      const organisationId = options.companyId()
      const issued =
        hookType.value === 'accounting'
          ? await subscribeAccountingWebhook(ctx, {
              organisationId,
              integrationId: hookKeyId.value,
              destination: parsedAlias.data,
            })
          : await subscribeCourseWebhook(ctx, {
              organisationId,
              integrationId: hookKeyId.value,
              destination: parsedAlias.data,
              premiumEvents: hookType.value === 'course_premium',
            })
      if (ctx.signal.aborted) return
      revealedSecret.value = {
        kind: 'webhook_secret',
        label: parsedAlias.data,
        value: issued.signing_secret,
      }
      hookDestination.value = ''
      notice.value = 'Webhook-Abonnement angelegt.'
      await load()
    } catch (cause) {
      if (!ctx.signal.aborted) error.value = integrationErrorMessage(classifyIntegrationError(cause))
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
  }

  async function confirmRevokeHook() {
    const target = confirmingRevokeHook.value
    const ctx = scopedCtx()
    if (!target || busy.value || ctx.signal.aborted) return
    confirmingRevokeHook.value = undefined
    busy.value = true
    error.value = ''
    notice.value = ''
    try {
      await revokeCompanyWebhook(ctx, options.companyId(), target.id)
      if (ctx.signal.aborted) return
      notice.value = `Webhook „${target.destination}“ widerrufen.`
      await load()
    } catch (cause) {
      if (!ctx.signal.aborted) error.value = integrationErrorMessage(classifyIntegrationError(cause))
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
  }

  async function replayDlq(hook: CompanyWebhook) {
    const ctx = scopedCtx()
    if (busy.value || ctx.signal.aborted) return
    busy.value = true
    error.value = ''
    notice.value = ''
    try {
      const result = await replayWebhookDlq(
        {
          baseUrl: String(runtimeConfig.supabaseUrl ?? ''),
          accessToken: ctx.session.access_token,
          apikey: String(runtimeConfig.supabasePublishableKey ?? '') || undefined,
          signal: ctx.signal,
        },
        {
          subscription_id: hook.id,
          company_id: options.companyId(),
        },
      )
      if (ctx.signal.aborted) return
      notice.value =
        result.replayed !== undefined
          ? `${result.replayed} fehlgeschlagene Zustellung(en) für „${hook.destination}“ erneut eingereiht.`
          : `Wiederholung für Webhook „${hook.destination}“ gestartet.`
      await load()
    } catch (cause) {
      if (ctx.signal.aborted) return
      if (
        cause instanceof ComplianceApiError &&
        (cause.status === 503 ||
          cause.status === 501 ||
          cause.status === 404 ||
          cause.code === 'dlq_replay_unavailable')
      ) {
        error.value = 'Das erneute Senden fehlgeschlagener Webhook-Zustellungen ist derzeit nicht verfügbar.'
      } else if (cause instanceof ComplianceApiError && (cause.status === 401 || cause.status === 403)) {
        error.value = integrationErrorMessage('denied')
      } else {
        error.value = 'Fehlgeschlagene Zustellungen konnten nicht erneut eingereiht werden.'
      }
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
  }

  return {
    keys,
    webhooks,
    loading,
    failure,
    webhooksDenied,
    busy,
    error,
    notice,
    keySearch,
    keyFilter,
    selectedKeyIds,
    confirmingBulkRevoke,
    hookSearch,
    hookFilter,
    selectedHookIds,
    confirmingBulkRevokeHooks,
    deliveryStatusFilter,
    revealedSecret,
    copied,
    copiedSnippet,
    keyLabel,
    keyScope,
    keyExpiryDate,
    rotatingKey,
    hookType,
    hookKeyId,
    hookDestination,
    confirmingRevokeKey,
    confirmingRevokeHook,
    filteredKeys,
    keyFilterChoices,
    activeFilteredKeys,
    selectedActiveKeys,
    allActiveSelected,
    filteredHooks,
    hookFilterChoices,
    activeFilteredHooks,
    selectedActiveHooks,
    allActiveHooksSelected,
    eligibleWebhookKeys,
    today,
    maxExpiryDate,
    curlSnippet,
    hmacSnippet,
    onDeliveryFilterChange,
    onKeyFilterChange,
    onHookFilterChange,
    onKeyScopeChange,
    onHookTypeChange,
    setKeySelected,
    selectAllActiveKeys,
    clearKeySelection,
    setHookSelected,
    selectAllActiveHooks,
    clearHookSelection,
    exportKeysCsv,
    exportWebhooksCsv,
    exportIntegrationsJson,
    copySnippet,
    copySecret,
    load,
    startRotate,
    cancelRotate,
    runBulkRevoke,
    runBulkRevokeHooks,
    submitKey,
    confirmRevokeKey,
    submitWebhook,
    confirmRevokeHook,
    replayDlq,
  }
}
