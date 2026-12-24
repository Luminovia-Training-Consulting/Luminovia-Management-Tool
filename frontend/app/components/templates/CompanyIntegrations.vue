<script setup lang="ts">
import { Check, Copy, Download, KeyRound, RefreshCw, ShieldAlert, Trash2, Webhook } from 'lucide-vue-next'
import { computed, onBeforeUnmount, onMounted, onScopeDispose, ref, shallowRef, watch } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Input from '~/components/ui/Input.vue'
import Label from '~/components/ui/Label.vue'
import Select from '~/components/ui/Select.vue'
import ToggleGroup, { type ToggleGroupChoice } from '~/components/ui/ToggleGroup.vue'
import type { ActiveCompany, CompanyContext } from '~/lib/company-directory'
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
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { formatDateTimeDe } from '~/lib/format-cache'

const props = defineProps<{
  ctx: CompanyContext
  company: ActiveCompany
}>()

const controller = new AbortController()
onScopeDispose(() => controller.abort())
const scopedCtx = () => ({ ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) })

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
const keyFilter = ref<'all' | 'active' | 'revoked'>('all')
const selectedKeyIds = shallowRef<ReadonlySet<string>>(new Set())
const confirmingBulkRevoke = ref(false)
const hookSearch = ref('')
const hookFilter = ref<'all' | 'active' | 'inactive'>('all')
const selectedHookIds = shallowRef<ReadonlySet<string>>(new Set())
const confirmingBulkRevokeHooks = ref(false)
const deliveryStatusFilter = ref<'all' | 'delivered' | 'failed' | 'pending'>('all')

function failedDeliveriesCount(hook: CompanyWebhook) {
  return hook.deliveries.filter((d) => d.state === 'failed').length
}

function filteredDeliveries(hook: CompanyWebhook) {
  const mode = deliveryStatusFilter.value
  if (mode === 'all') return hook.deliveries
  if (mode === 'delivered')
    return hook.deliveries.filter((d) => d.state === 'delivered' || d.state === 'sent')
  return hook.deliveries.filter((d) => d.state === mode)
}

function onDeliveryFilterChange(value: unknown) {
  if (value === 'all' || value === 'delivered' || value === 'failed' || value === 'pending') {
    deliveryStatusFilter.value = value
  }
}

const deliveryFilterChoices: ToggleGroupChoice[] = [
  { value: 'all', label: 'Alle' },
  { value: 'delivered', label: 'Zugestellt' },
  { value: 'failed', label: 'Fehlgeschlagen' },
  { value: 'pending', label: 'Ausstehend' },
]

// One-time revealed secret card
const revealedSecret = shallowRef<{ kind: 'api_key' | 'webhook_secret'; label: string; value: string }>()
const lastIssuedScope = ref<IntegrationScope>()
const copied = ref(false)
const copiedSnippet = ref('')
let copiedSnippetTimer: ReturnType<typeof setTimeout> | undefined
onBeforeUnmount(() => clearTimeout(copiedSnippetTimer))

// Key form
const keyLabel = ref('')
const keyScope = ref<IntegrationScope>('courses.read')
const keyExpiryDate = ref('')
const rotatingKey = shallowRef<IntegrationKey>()

// Webhook form
const hookType = ref<'course' | 'course_premium' | 'accounting'>('course')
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
  revealedSecret.value?.kind === 'api_key' && lastIssuedScope.value ? lastIssuedScope.value : keyScope.value,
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

function onKeyFilterChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'revoked') keyFilter.value = value
}

function onHookFilterChange(value: unknown) {
  if (value === 'all' || value === 'active' || value === 'inactive') hookFilter.value = value
}

function toggleKeySelect(id: string) {
  const next = new Set(selectedKeyIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedKeyIds.value = next
}

function selectAllActiveKeys() {
  selectedKeyIds.value = new Set(activeFilteredKeys.value.map((item) => item.id))
}

function clearKeySelection() {
  selectedKeyIds.value = new Set()
}

function toggleHookSelect(id: string) {
  const next = new Set(selectedHookIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedHookIds.value = next
}

function selectAllActiveHooks() {
  selectedHookIds.value = new Set(activeFilteredHooks.value.map((hook) => hook.id))
}

function clearHookSelection() {
  selectedHookIds.value = new Set()
}

const exportKeyTargets = computed(() =>
  selectedActiveKeys.value.length ? selectedActiveKeys.value : filteredKeys.value,
)
const exportHookTargets = computed(() =>
  selectedActiveHooks.value.length ? selectedActiveHooks.value : filteredHooks.value,
)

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
            company_id: props.company.id,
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

function errorMessage(kind: ReturnType<typeof classifyIntegrationError>): string {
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

function deliveryVariant(state: string) {
  if (state === 'delivered' || state === 'sent') return 'success'
  if (state === 'failed') return 'destructive'
  if (state === 'cancelled') return 'neutral'
  return 'warning'
}

function deliveryLabel(state: string) {
  if (state === 'delivered' || state === 'sent') return 'Zugestellt'
  if (state === 'failed') return 'Fehlgeschlagen'
  if (state === 'cancelled') return 'Abgebrochen'
  if (state === 'pending') return 'Ausstehend'
  return state
}

async function load() {
  const ctx = scopedCtx()
  if (ctx.signal.aborted) return
  loading.value = true
  failure.value = undefined
  webhooksDenied.value = false
  try {
    const keyList = await listIntegrationKeys(ctx, props.company.id)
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
    const hookList = await listCompanyWebhooks(ctx, props.company.id)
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
        error.value = errorMessage('unavailable')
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
        await revokeCompanyWebhook(ctx, props.company.id, hook.id)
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

function buildExpiryIso(): string | null {
  if (!keyExpiryDate.value) return null
  return new Date(`${keyExpiryDate.value}T23:59:59Z`).toISOString()
}

async function submitKey() {
  const ctx = scopedCtx()
  if (busy.value || ctx.signal.aborted) return
  const label = keyLabel.value.trim()
  if (!label || label.length > 120) {
    error.value = errorMessage('invalid')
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
    const issued =
      issuedScope === 'courses.read'
        ? await issueIntegrationKey(ctx, {
            organisationId: props.company.id,
            label,
            expiresAt,
            rotateId: rotate?.id ?? null,
            expectedVersion: rotate?.version ?? null,
          })
        : await issueScopedIntegrationKey(ctx, {
            organisationId: props.company.id,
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
    if (!ctx.signal.aborted) error.value = errorMessage(classifyIntegrationError(cause))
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
    if (!ctx.signal.aborted) error.value = errorMessage(classifyIntegrationError(cause))
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}

async function submitWebhook() {
  const ctx = scopedCtx()
  if (busy.value || ctx.signal.aborted) return
  const parsedAlias = webhookDestinationSchema.safeParse(hookDestination.value)
  if (!parsedAlias.success || !hookKeyId.value) {
    error.value = errorMessage('invalid')
    return
  }
  busy.value = true
  error.value = ''
  notice.value = ''
  revealedSecret.value = undefined
  copied.value = false
  try {
    const issued =
      hookType.value === 'accounting'
        ? await subscribeAccountingWebhook(ctx, {
            organisationId: props.company.id,
            integrationId: hookKeyId.value,
            destination: parsedAlias.data,
          })
        : await subscribeCourseWebhook(ctx, {
            organisationId: props.company.id,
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
    if (!ctx.signal.aborted) error.value = errorMessage(classifyIntegrationError(cause))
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
    await revokeCompanyWebhook(ctx, props.company.id, target.id)
    if (ctx.signal.aborted) return
    notice.value = `Webhook „${target.destination}“ widerrufen.`
    await load()
  } catch (cause) {
    if (!ctx.signal.aborted) error.value = errorMessage(classifyIntegrationError(cause))
  } finally {
    if (!ctx.signal.aborted) busy.value = false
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

onMounted(() => void load())
</script>

<template>
  <section class="grid min-w-0 gap-5 text-sm" aria-label="Integrationen und Webhooks">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display font-semibold">Integrationen &amp; Webhooks</h3>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          v-if="filteredKeys.length"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="loading || busy"
          @click="exportKeysCsv"
        >
          <Download class="size-3.5" aria-hidden="true" />
          Schlüssel CSV{{ selectedActiveKeys.length ? ` (${selectedActiveKeys.length})` : '' }}
        </Button>
        <Button
          v-if="filteredHooks.length"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="loading || busy"
          @click="exportWebhooksCsv"
        >
          <Download class="size-3.5" aria-hidden="true" />
          Webhooks CSV{{ selectedActiveHooks.length ? ` (${selectedActiveHooks.length})` : '' }}
        </Button>
        <Button
          v-if="keys.length || webhooks.length"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="loading || busy"
          @click="exportIntegrationsJson"
        >
          <Download class="size-3.5" aria-hidden="true" />
          JSON{{
            selectedActiveKeys.length || selectedActiveHooks.length
              ? ` (${selectedActiveKeys.length + selectedActiveHooks.length})`
              : ''
          }}
        </Button>
        <Button variant="outline" size="sm" shape="pill" :disabled="loading || busy" @click="load">
          <RefreshCw class="size-4" aria-hidden="true" />
          Aktualisieren
        </Button>
      </div>
    </div>

    <Alert v-if="notice" tone="success">{{ notice }}</Alert>
    <Alert v-if="error" tone="destructive">{{ error }}</Alert>

    <Card
      v-if="revealedSecret"
      accent="yellow"
      class="grid gap-3 rounded-xl border border-warning/60 bg-warning/10 p-4"
      role="status"
    >
      <div class="flex items-start gap-2">
        <ShieldAlert class="mt-0.5 size-4 shrink-0 text-warning" aria-hidden="true" />
        <div class="min-w-0 flex-1 space-y-1">
          <p class="font-semibold">
            {{
              revealedSecret.kind === 'api_key'
                ? 'API-Schlüssel jetzt sichern'
                : 'Webhook-Signierschlüssel jetzt sichern'
            }}
            ({{ revealedSecret.label }})
          </p>
          <p class="text-xs text-muted-foreground">
            Dieses Geheimnis wird aus Sicherheitsgründen <strong>nur einmal</strong> angezeigt und kann später
            nicht erneut abgerufen werden. Verwahre es sicher im Zielsystem.
          </p>
        </div>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <code
          class="min-w-0 flex-1 rounded-lg border border-hairline bg-elevated px-3 py-2 font-mono text-xs break-all select-all"
        >
          {{ revealedSecret.value }}
        </code>
        <Button type="button" size="sm" variant="outline" shape="pill" @click="copySecret">
          <Check v-if="copied" class="size-4" aria-hidden="true" />
          <Copy v-else class="size-4" aria-hidden="true" />
          {{ copied ? 'Kopiert' : 'Kopieren' }}
        </Button>
        <Button type="button" size="sm" variant="ghost" shape="pill" @click="revealedSecret = undefined">
          Verstanden, ausblenden
        </Button>
      </div>
    </Card>

    <AsyncState v-if="loading && !keys.length && !failure" state="loading" />
    <AsyncState v-else-if="failure" :state="failure" @retry="load" />
    <template v-else>
      <div class="grid gap-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <KeyRound class="size-4 text-muted-foreground" aria-hidden="true" />
            <h4 class="font-semibold">API-Schlüssel</h4>
          </div>
          <ToggleGroup
            v-if="keys.length"
            :model-value="keyFilter"
            :items="keyFilterChoices"
            label="API-Schlüssel filtern"
            @update:model-value="onKeyFilterChange"
          />
        </div>
        <SearchField
          v-if="keys.length"
          v-model="keySearch"
          label="API-Schlüssel durchsuchen"
          placeholder="Bezeichnung, Umfang oder ID"
          :disabled="busy"
        />
        <div
          v-if="activeFilteredKeys.length"
          class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
        >
          <span class="font-medium tabular-nums">{{ selectedActiveKeys.length }} ausgewählt</span>
          <Button
            v-if="!allActiveSelected"
            size="sm"
            variant="outline"
            shape="pill"
            :disabled="busy"
            @click="selectAllActiveKeys"
          >
            Alle aktiven auswählen
          </Button>
          <Button
            v-if="selectedActiveKeys.length"
            size="sm"
            variant="ghost"
            shape="pill"
            :disabled="busy"
            @click="clearKeySelection"
          >
            Auswahl aufheben
          </Button>
          <Button
            v-if="selectedActiveKeys.length"
            size="sm"
            variant="destructive"
            shape="pill"
            :disabled="busy"
            @click="confirmingBulkRevoke = true"
          >
            <Trash2 class="size-3.5" aria-hidden="true" />
            Auswahl widerrufen ({{ selectedActiveKeys.length }})
          </Button>
        </div>
        <AsyncState v-if="!keys.length" state="empty" message="Noch keine API-Schlüssel vorhanden." />
        <AsyncState
          v-else-if="!filteredKeys.length"
          state="empty"
          message="Keine API-Schlüssel für diesen Filter."
        />
        <ul v-else class="divide-y divide-hairline rounded-xl border border-hairline">
          <li v-for="item in filteredKeys" :key="item.id" class="list-row-virtual grid gap-2 p-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex min-w-0 flex-wrap items-center gap-2">
                <Checkbox
                  v-if="!item.revoked_at"
                  :model-value="selectedKeyIds.has(item.id)"
                  :disabled="busy"
                  :aria-label="'API-Schlüssel auswählen: ' + item.label"
                  class="shrink-0"
                  @update:model-value="toggleKeySelect(item.id)"
                />
                <strong class="font-medium wrap-anywhere">{{ item.label }}</strong>
                <Badge variant="outline">{{ item.scope }}</Badge>
                <Badge v-if="item.revoked_at" variant="destructive">Widerrufen</Badge>
                <Badge v-else variant="success">Aktiv</Badge>
                <Badge v-if="item.webhook_eligible && !item.revoked_at" variant="secondary">
                  Webhook-fähig
                </Badge>
                <Button
                  type="button"
                  size="icon-sm"
                  variant="ghost"
                  shape="pill"
                  aria-label="Schlüssel-ID kopieren"
                  @click="copySnippet('keyid:' + item.id, item.id)"
                >
                  <Check v-if="copiedSnippet === 'keyid:' + item.id" class="size-3.5" aria-hidden="true" />
                  <Copy v-else class="size-3.5" aria-hidden="true" />
                </Button>
              </div>
              <div v-if="!item.revoked_at" class="flex flex-wrap gap-1.5">
                <Button size="sm" variant="outline" shape="pill" :disabled="busy" @click="startRotate(item)">
                  Rotieren
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  shape="pill"
                  class="text-danger hover:bg-danger/10 hover:text-danger"
                  :disabled="busy"
                  @click="confirmingRevokeKey = item"
                >
                  Widerrufen
                </Button>
              </div>
            </div>
            <p class="text-xs text-muted-foreground tabular-nums">
              Erstellt: {{ formatDateTimeDe(item.created_at) }}
              <span v-if="item.expires_at"> · Gültig bis: {{ formatDateTimeDe(item.expires_at) }}</span>
              <span v-else> · Unbefristet</span>
              <span v-if="item.last_used_at">
                · Zuletzt genutzt: {{ formatDateTimeDe(item.last_used_at) }}</span
              >
              <span> · v{{ item.version }}</span>
            </p>
          </li>
        </ul>

        <form
          class="grid gap-3 rounded-xl border border-hairline bg-surface-muted/30 p-3"
          @submit.prevent="submitKey"
        >
          <p class="font-medium">
            {{
              rotatingKey ? `API-Schlüssel rotieren: ${rotatingKey.label}` : 'Neuen API-Schlüssel ausstellen'
            }}
          </p>
          <div class="grid gap-3 sm:grid-cols-2">
            <div class="grid gap-1.5">
              <Label for="integration-key-label">Bezeichnung</Label>
              <Input
                id="integration-key-label"
                v-model="keyLabel"
                required
                maxlength="120"
                placeholder="z. B. ERP-Synchronisation"
                :disabled="busy"
              />
            </div>
            <div class="grid gap-1.5">
              <Label for="integration-key-scope">Berechtigungsumfang</Label>
              <Select id="integration-key-scope" v-model="keyScope" :disabled="busy || Boolean(rotatingKey)">
                <option v-for="(label, scope) in INTEGRATION_SCOPE_LABELS" :key="scope" :value="scope">
                  {{ label }}
                </option>
              </Select>
            </div>
            <div class="grid gap-1.5 sm:col-span-2">
              <Label for="integration-key-expiry">Ablaufdatum (optional, max. 180 Tage)</Label>
              <Input
                id="integration-key-expiry"
                v-model="keyExpiryDate"
                type="date"
                :min="today"
                :max="maxExpiryDate"
                :disabled="busy"
              />
            </div>
          </div>
          <div class="flex flex-wrap gap-2">
            <Button type="submit" size="sm" shape="pill" :disabled="busy || !keyLabel.trim()">
              {{ rotatingKey ? 'Rotation durchführen' : 'Schlüssel ausstellen' }}
            </Button>
            <Button
              v-if="rotatingKey"
              type="button"
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="busy"
              @click="cancelRotate"
            >
              Abbrechen
            </Button>
          </div>
        </form>

        <Disclosure label="Integrations-Codebeispiele (cURL &amp; HMAC-SHA256)">
          <div class="grid gap-3 pt-2 text-xs">
            <div class="grid gap-1.5 rounded-lg border border-hairline bg-surface-muted/30 p-3">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="font-medium">API-Beispiel (cURL)</span>
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  shape="pill"
                  @click="copySnippet('curl', curlSnippet)"
                >
                  <Check v-if="copiedSnippet === 'curl'" class="size-3.5" aria-hidden="true" />
                  <Copy v-else class="size-3.5" aria-hidden="true" />
                  {{ copiedSnippet === 'curl' ? 'Kopiert' : 'cURL kopieren' }}
                </Button>
              </div>
              <pre class="overflow-x-auto font-mono break-all whitespace-pre-wrap">{{ curlSnippet }}</pre>
            </div>
            <div class="grid gap-1.5 rounded-lg border border-hairline bg-surface-muted/30 p-3">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="font-medium">Webhook-Signaturprüfung (HMAC-SHA256, Node.js)</span>
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  shape="pill"
                  @click="copySnippet('hmac', hmacSnippet)"
                >
                  <Check v-if="copiedSnippet === 'hmac'" class="size-3.5" aria-hidden="true" />
                  <Copy v-else class="size-3.5" aria-hidden="true" />
                  {{ copiedSnippet === 'hmac' ? 'Kopiert' : 'Snippet kopieren' }}
                </Button>
              </div>
              <pre class="overflow-x-auto font-mono whitespace-pre-wrap">{{ hmacSnippet }}</pre>
            </div>
          </div>
        </Disclosure>
      </div>

      <div class="grid gap-3 border-t border-hairline pt-4">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <Webhook class="size-4 text-muted-foreground" aria-hidden="true" />
            <h4 class="font-semibold">Signierte Webhooks</h4>
          </div>
          <ToggleGroup
            v-if="webhooks.length && !webhooksDenied"
            :model-value="hookFilter"
            :items="hookFilterChoices"
            label="Webhooks filtern"
            @update:model-value="onHookFilterChange"
          />
        </div>
        <Alert v-if="webhooksDenied" tone="info">
          Für dieses Konto sind keine Administratorrechte zum Verwalten von Webhooks vorhanden.
        </Alert>
        <template v-else>
          <SearchField
            v-if="webhooks.length"
            v-model="hookSearch"
            label="Webhooks durchsuchen"
            placeholder="Zielalias, Schlüssel oder ID"
            :disabled="busy"
          />
          <div
            v-if="activeFilteredHooks.length"
            class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
          >
            <span class="font-medium tabular-nums">{{ selectedActiveHooks.length }} ausgewählt</span>
            <Button
              v-if="!allActiveHooksSelected"
              size="sm"
              variant="outline"
              shape="pill"
              :disabled="busy"
              @click="selectAllActiveHooks"
            >
              Alle aktiven auswählen
            </Button>
            <Button
              v-if="selectedActiveHooks.length"
              size="sm"
              variant="ghost"
              shape="pill"
              :disabled="busy"
              @click="clearHookSelection"
            >
              Auswahl aufheben
            </Button>
            <Button
              v-if="selectedActiveHooks.length"
              size="sm"
              variant="destructive"
              shape="pill"
              :disabled="busy"
              @click="confirmingBulkRevokeHooks = true"
            >
              <Trash2 class="size-3.5" aria-hidden="true" />
              Auswahl widerrufen ({{ selectedActiveHooks.length }})
            </Button>
          </div>
          <AsyncState v-if="!webhooks.length" state="empty" message="Keine Webhooks abonniert." />
          <AsyncState
            v-else-if="!filteredHooks.length"
            state="empty"
            message="Keine Webhooks für diesen Filter."
          />
          <ul v-else class="divide-y divide-hairline rounded-xl border border-hairline">
            <li v-for="hook in filteredHooks" :key="hook.id" class="list-row-virtual grid gap-2 p-3">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex min-w-0 flex-wrap items-center gap-2">
                  <Checkbox
                    v-if="hook.active"
                    :model-value="selectedHookIds.has(hook.id)"
                    :disabled="busy"
                    :aria-label="'Webhook auswählen: ' + hook.destination"
                    class="shrink-0"
                    @update:model-value="toggleHookSelect(hook.id)"
                  />
                  <strong class="font-medium wrap-anywhere">{{ hook.destination }}</strong>
                  <Button
                    type="button"
                    size="icon-sm"
                    variant="ghost"
                    shape="pill"
                    aria-label="Zielalias kopieren"
                    @click="copySnippet('dest:' + hook.id, hook.destination)"
                  >
                    <Check v-if="copiedSnippet === 'dest:' + hook.id" class="size-3.5" aria-hidden="true" />
                    <Copy v-else class="size-3.5" aria-hidden="true" />
                  </Button>
                  <Badge :variant="hook.active ? 'success' : 'neutral'">
                    {{ hook.active ? 'Aktiv' : 'Inaktiv' }}
                  </Badge>
                  <Badge v-if="hook.accounting_events" variant="secondary">Buchhaltung</Badge>
                  <Badge v-else-if="hook.premium_events" variant="tone">Kurse (Premium)</Badge>
                  <Badge v-else variant="outline">Kurse</Badge>
                  <Button
                    type="button"
                    size="icon-sm"
                    variant="ghost"
                    shape="pill"
                    aria-label="Webhook-ID kopieren"
                    @click="copySnippet('hookid:' + hook.id, hook.id)"
                  >
                    <Check v-if="copiedSnippet === 'hookid:' + hook.id" class="size-3.5" aria-hidden="true" />
                    <Copy v-else class="size-3.5" aria-hidden="true" />
                  </Button>
                </div>
                <Button
                  v-if="hook.active"
                  size="sm"
                  variant="ghost"
                  shape="pill"
                  class="text-danger hover:bg-danger/10 hover:text-danger"
                  :disabled="busy"
                  @click="confirmingRevokeHook = hook"
                >
                  Widerrufen
                </Button>
              </div>
              <p class="text-xs text-muted-foreground tabular-nums">
                Schlüssel: {{ hook.integration_label }} · Erstellt: {{ formatDateTimeDe(hook.created_at) }}
              </p>
              <Disclosure
                v-if="hook.deliveries.length"
                :label="
                  failedDeliveriesCount(hook)
                    ? `Letzte Zustellungen (${hook.deliveries.length}) · ${failedDeliveriesCount(hook)} fehlgeschlagen`
                    : `Letzte Zustellungen (${hook.deliveries.length})`
                "
              >
                <div class="grid gap-2 pt-2">
                  <ToggleGroup
                    :model-value="deliveryStatusFilter"
                    :items="deliveryFilterChoices"
                    label="Zustellungen nach Status filtern"
                    @update:model-value="onDeliveryFilterChange"
                  />
                  <ul v-if="filteredDeliveries(hook).length" class="divide-y divide-hairline/70 text-xs">
                    <li
                      v-for="delivery in filteredDeliveries(hook)"
                      :key="delivery.id"
                      class="flex flex-wrap items-center justify-between gap-2 py-1.5"
                    >
                      <span class="font-mono wrap-anywhere">{{ delivery.event_type }}</span>
                      <div class="flex flex-wrap items-center gap-2 tabular-nums">
                        <Badge :variant="deliveryVariant(delivery.state)">
                          {{ deliveryLabel(delivery.state) }}
                        </Badge>
                        <span class="text-muted-foreground">Versuche: {{ delivery.attempts }}</span>
                        <span class="text-muted-foreground">{{
                          formatDateTimeDe(delivery.occurred_at)
                        }}</span>
                      </div>
                    </li>
                  </ul>
                  <p v-else class="text-xs text-muted-foreground">
                    Keine Zustellungen für diesen Statusfilter.
                  </p>
                </div>
              </Disclosure>
            </li>
          </ul>

          <form
            class="grid gap-3 rounded-xl border border-hairline bg-surface-muted/30 p-3"
            @submit.prevent="submitWebhook"
          >
            <p class="font-medium">Neuen Webhook abonnieren</p>
            <p v-if="!eligibleWebhookKeys.length" class="text-xs text-muted-foreground">
              Stelle zuerst einen aktiven API-Schlüssel mit Umfang <code>courses.read</code> aus.
            </p>
            <div v-else class="grid gap-3 sm:grid-cols-2">
              <div class="grid gap-1.5">
                <Label for="webhook-type">Ereignistyp</Label>
                <Select id="webhook-type" v-model="hookType" :disabled="busy">
                  <option value="course">Kursereignisse (Standard)</option>
                  <option value="course_premium">Kursereignisse (Premium)</option>
                  <option value="accounting">Buchhaltungsereignisse</option>
                </Select>
              </div>
              <div class="grid gap-1.5">
                <Label for="webhook-key">API-Schlüssel</Label>
                <Select id="webhook-key" v-model="hookKeyId" :disabled="busy">
                  <option v-for="key in eligibleWebhookKeys" :key="key.id" :value="key.id">
                    {{ key.label }}
                  </option>
                </Select>
              </div>
              <div class="grid gap-1.5 sm:col-span-2">
                <Label for="webhook-destination">Zielalias (vom Betreiber freigegeben)</Label>
                <Input
                  id="webhook-destination"
                  v-model="hookDestination"
                  required
                  maxlength="40"
                  placeholder="z. B. kunde-erp-prod"
                  :disabled="busy"
                />
                <p class="text-xs text-muted-foreground">
                  1–40 Zeichen, beginnt mit Kleinbuchstabe, danach Kleinbuchstaben, Ziffern oder Bindestrich.
                </p>
              </div>
            </div>
            <div v-if="eligibleWebhookKeys.length" class="flex flex-wrap gap-2">
              <Button
                type="submit"
                size="sm"
                shape="pill"
                :disabled="busy || !hookKeyId || !hookDestination.trim()"
              >
                Webhook abonnieren
              </Button>
            </div>
          </form>
        </template>
      </div>
    </template>

    <Dialog
      v-if="confirmingBulkRevoke"
      :open="confirmingBulkRevoke"
      title="Ausgewählte API-Schlüssel widerrufen"
      :description="`${selectedActiveKeys.length} aktive API-Schlüssel.`"
      @update:open="!$event && !busy && (confirmingBulkRevoke = false)"
    >
      <p class="text-sm text-muted-foreground">
        Alle Anfragen mit den ausgewählten Schlüsseln werden sofort abgelehnt. Diese Aktion kann nicht
        rückgängig gemacht werden.
      </p>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="busy" @click="confirmingBulkRevoke = false">
            Abbrechen
          </Button>
          <Button variant="destructive" shape="pill" :disabled="busy" @click="runBulkRevoke">
            Widerrufen bestätigen
          </Button>
        </div>
      </template>
    </Dialog>

    <Dialog
      v-if="confirmingBulkRevokeHooks"
      :open="confirmingBulkRevokeHooks"
      title="Ausgewählte Webhooks widerrufen"
      :description="`${selectedActiveHooks.length} aktive Webhooks.`"
      @update:open="!$event && !busy && (confirmingBulkRevokeHooks = false)"
    >
      <p class="text-sm text-muted-foreground">
        Ausstehende Zustellungen an die ausgewählten Zielaliase werden abgebrochen.
      </p>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="busy" @click="confirmingBulkRevokeHooks = false">
            Abbrechen
          </Button>
          <Button variant="destructive" shape="pill" :disabled="busy" @click="runBulkRevokeHooks">
            Widerrufen bestätigen
          </Button>
        </div>
      </template>
    </Dialog>

    <Dialog
      v-if="confirmingRevokeKey"
      :open="!!confirmingRevokeKey"
      title="API-Schlüssel widerrufen"
      :description="confirmingRevokeKey.label"
      @update:open="!$event && (confirmingRevokeKey = undefined)"
    >
      <p class="text-sm text-muted-foreground">
        Anfragen mit diesem Schlüssel werden sofort abgelehnt. Diese Aktion kann nicht rückgängig gemacht
        werden.
      </p>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="busy" @click="confirmingRevokeKey = undefined">
            Abbrechen
          </Button>
          <Button variant="destructive" shape="pill" :disabled="busy" @click="confirmRevokeKey">
            Widerrufen bestätigen
          </Button>
        </div>
      </template>
    </Dialog>

    <Dialog
      v-if="confirmingRevokeHook"
      :open="!!confirmingRevokeHook"
      title="Webhook widerrufen"
      :description="confirmingRevokeHook.destination"
      @update:open="!$event && (confirmingRevokeHook = undefined)"
    >
      <p class="text-sm text-muted-foreground">
        Ausstehende Zustellungen an diesen Zielalias werden abgebrochen.
      </p>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="outline" shape="pill" :disabled="busy" @click="confirmingRevokeHook = undefined">
            Abbrechen
          </Button>
          <Button variant="destructive" shape="pill" :disabled="busy" @click="confirmRevokeHook">
            Widerrufen bestätigen
          </Button>
        </div>
      </template>
    </Dialog>
  </section>
</template>
