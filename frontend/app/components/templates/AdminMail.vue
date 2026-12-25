<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from '#app'
import { z } from 'zod'
import type { AdminContext } from '~/lib/admin'
import { adminFailure } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { formatDateTimeDe } from '~/lib/format-cache'
import { assertCurrent } from '~/lib/portal-setup'
import {
  invalidatePortalQueriesForUser,
  peekPortalQuery,
  portalDomainKey,
  swrPortalQuery,
} from '~/lib/query-client'
import { safeRandomUuid } from '~/lib/random-uuid'
import { scopedRpc } from '~/lib/scoped-rpc'
import {
  failures,
  mailConfig,
  mailRuntime,
  mayRetry,
  retryDelivery,
  testMail,
  availableProtocols,
  type Protocol,
  type Delivery,
  type MailConfig,
  type MailRuntime,
} from '~/lib/admin-mail'
import { portalCardClass } from '~/lib/tones'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ConfirmDialog from '~/components/molecules/ConfirmDialog.vue'

const AdminMailEdit = defineAsyncComponent(() => import('~/components/templates/AdminMailEdit.vue'))

const props = defineProps<{ ctx: AdminContext }>()
const protocols = availableProtocols(props.ctx)
const readOnly = props.ctx.academy?.writable === false
const mailCacheLogicalKey = props.ctx.academy
  ? `admin-mail:academy:${props.ctx.academy.installationId}`
  : `admin-mail:internal:${props.ctx.permissions.join(',')}`
const MAIL_CACHE_TTL_MS = 20_000
type MailSnapshot = {
  config: MailConfig
  runtime: MailRuntime | undefined
  failed: Delivery[] | undefined
}
const route = useRoute()
const router = useRouter()
const config = shallowRef<MailConfig>()
const runtime = shallowRef<MailRuntime>()
const failed = shallowRef<Delivery[]>()
const error = ref<'unavailable' | 'denied'>()
const editing = ref(false)
const editSaving = ref(false)
const busy = ref(false)
const bulkBusy = ref(false)
const queueBusy = ref<Protocol>()
const queueFeedback = ref<{ tone: 'success' | 'destructive'; text: string }>()
const message = ref('')
const messageTone = ref<'success' | 'destructive' | 'info'>('info')
const retry = shallowRef<Delivery>()
const retryEmail = ref('')
const retryEmailError = ref('')
const protocol = ref<Protocol>()
const sendToSelf = ref(false)
const failureSearch = ref('')
const kindFilter = ref<'all' | 'invitation' | 'course'>(
  route.query.kind === 'invitation' ? 'invitation' : route.query.kind === 'course' ? 'course' : 'all',
)
const kindFilterItems: Array<{ label: string; value: 'all' | 'invitation' | 'course' }> = [
  { label: 'Alle Typen', value: 'all' },
  { label: 'Einladungen', value: 'invitation' },
  { label: 'Kursnachrichten', value: 'course' },
]
const selectedKeys = shallowRef<ReadonlySet<string>>(new Set())
const keys = new Map<string, string>()
const labels = { pending: 'Wartet', running: 'Läuft', succeeded: 'Erfolgreich', failed: 'Fehlgeschlagen' }

const deliveryKey = (item: Delivery) => `${item.kind}:${item.id}`
const isInvitationQueryActive = computed(() => route.query.kind === 'invitation')

watch(
  () => route.query.kind,
  (next) => {
    if (next === 'invitation') kindFilter.value = 'invitation'
    else if (next === 'course') kindFilter.value = 'course'
    else kindFilter.value = 'all'
  },
)

const visibleFailures = computed(() => {
  const term = failureSearch.value.trim().toLocaleLowerCase('de')
  return (failed.value ?? []).filter((item) => {
    if (kindFilter.value !== 'all' && item.kind !== kindFilter.value) return false
    if (!term) return true
    return [item.recipient ?? '', item.error_code ?? ''].some((val) =>
      val.toLocaleLowerCase('de').includes(term),
    )
  })
})
const retryableVisible = computed(() => visibleFailures.value.filter((item) => mayRetry(props.ctx, item)))
const selectedVisible = computed(() =>
  visibleFailures.value.filter((item) => selectedKeys.value.has(deliveryKey(item))),
)
const selectedRetryable = computed(() =>
  retryableVisible.value.filter((item) => selectedKeys.value.has(deliveryKey(item))),
)
const allSelected = computed(
  () =>
    visibleFailures.value.length > 0 &&
    visibleFailures.value.every((item) => selectedKeys.value.has(deliveryKey(item))),
)

watch([kindFilter, failureSearch], () => {
  const valid = new Set(visibleFailures.value.map(deliveryKey))
  const next = new Set([...selectedKeys.value].filter((k) => valid.has(k)))
  if (next.size !== selectedKeys.value.size) selectedKeys.value = next
})

function clearKindFilter() {
  kindFilter.value = 'all'
  if (route.query.kind) {
    void router.replace({ path: route.path, query: { ...route.query, kind: undefined } })
  }
}

function toggleSelect(item: Delivery) {
  const k = deliveryKey(item)
  const next = new Set(selectedKeys.value)
  if (next.has(k)) next.delete(k)
  else next.add(k)
  selectedKeys.value = next
}

function selectAllVisible() {
  selectedKeys.value = new Set(visibleFailures.value.map(deliveryKey))
}

function selectAllRetryable() {
  selectedKeys.value = new Set(retryableVisible.value.map(deliveryKey))
}

function clearSelection() {
  selectedKeys.value = new Set()
}

function exportTargets() {
  return selectedVisible.value.length ? selectedVisible.value : visibleFailures.value
}

function exportFailuresCsv() {
  const selectedRows = exportTargets()
  if (!selectedRows.length) return
  downloadCsv(
    'luminovia-zustellprobleme.csv',
    ['ID', 'Typ', 'Status', 'Empfänger', 'Fehlgeschlagen am', 'Fehlercode', 'Wiederholbar'],
    selectedRows.map((item) => [
      item.id,
      item.kind === 'invitation' ? 'Einladung' : 'Kursnachricht',
      item.status === 'uncertain' ? 'Zustellung unklar' : 'Fehlgeschlagen',
      item.recipient ?? '',
      formatDateTimeDe(item.failed_at),
      item.error_code ?? '',
      mayRetry(props.ctx, item) ? 'Ja' : 'Nein',
    ]),
  )
}

function exportFailuresJson() {
  const selectedRows = exportTargets()
  if (!selectedRows.length) return
  saveBlob(
    new Blob(
      [
        JSON.stringify(
          {
            exported_at: new Date().toISOString(),
            count: selectedRows.length,
            failures: selectedRows.map((item) => ({ ...item, retryable: mayRetry(props.ctx, item) })),
          },
          null,
          2,
        ),
      ],
      { type: 'application/json' },
    ),
    'luminovia-zustellprobleme.json',
  )
}

function applySnapshot(snapshot: MailSnapshot) {
  config.value = snapshot.config
  runtime.value = snapshot.runtime
  failed.value = snapshot.failed
}

function mailEntryKey() {
  return portalDomainKey(props.ctx.session.user.id, mailCacheLogicalKey)
}

async function fetchMailSnapshot(signal: AbortSignal): Promise<MailSnapshot> {
  const scoped = { ...props.ctx, signal }
  const [configResult, runtimeResult, failuresResult] = await Promise.allSettled([
    mailConfig(scoped),
    mailRuntime(scoped),
    failures(scoped),
  ])
  if (configResult.status === 'rejected') throw configResult.reason
  return {
    config: configResult.value,
    runtime: runtimeResult.status === 'fulfilled' ? runtimeResult.value : undefined,
    failed: failuresResult.status === 'fulfilled' ? failuresResult.value : undefined,
  }
}

async function load(options?: { keepFeedback?: boolean; force?: boolean }) {
  const force = options?.force ?? false
  const entryKey = mailEntryKey()
  editing.value = false
  editSaving.value = false
  error.value = undefined
  retry.value = undefined
  retryEmail.value = ''
  retryEmailError.value = ''
  protocol.value = undefined
  sendToSelf.value = false
  if (!options?.keepFeedback) {
    queueFeedback.value = undefined
  }
  clearSelection()
  if (force) {
    invalidatePortalQueriesForUser(props.ctx.session.user.id, mailCacheLogicalKey)
  } else {
    const cached = peekPortalQuery<MailSnapshot>(entryKey)
    if (cached) applySnapshot(cached)
  }
  busy.value = true
  try {
    const snapshot = await swrPortalQuery(
      entryKey,
      MAIL_CACHE_TTL_MS,
      (sharedSignal) => fetchMailSnapshot(sharedSignal),
      (fresh) => {
        if (props.ctx.signal.aborted) return
        applySnapshot(fresh)
      },
      props.ctx.signal,
    )
    if (props.ctx.signal.aborted) return
    applySnapshot(snapshot)
  } catch (cause) {
    if (!props.ctx.signal.aborted && !config.value) error.value = adminFailure(cause)
  } finally {
    busy.value = false
  }
}
void load()

async function onSaved() {
  editSaving.value = false
  editing.value = false
  message.value = 'E-Mail-Einstellungen gespeichert.'
  messageTone.value = 'success'
  await load({ keepFeedback: true, force: true })
}

async function queueConnectionTest(target: Protocol) {
  if (
    readOnly ||
    busy.value ||
    editSaving.value ||
    bulkBusy.value ||
    queueBusy.value ||
    protocol.value ||
    retry.value ||
    !config.value?.[target].enabled ||
    !config.value[target].credentials_configured ||
    (props.ctx.academy && target !== 'smtp')
  )
    return
  queueBusy.value = target
  queueFeedback.value = undefined
  message.value = ''
  try {
    const raw = await scopedRpc(props.ctx, 'queue_mail_connection_test', { p_protocol: target })
    if (props.ctx.signal.aborted) return
    const ticket = z.string().min(1).safeParse(raw)
    queueFeedback.value = {
      tone: 'success',
      text: ticket.success
        ? `${target.toUpperCase()}-Verbindungstest eingereiht (Ticket ${ticket.data}). Der Status wird unter „Letzter Test“ aktualisiert.`
        : `${target.toUpperCase()}-Verbindungstest wurde eingereiht. Der Status wird unter „Letzter Test“ aktualisiert.`,
    }
    invalidatePortalQueriesForUser(props.ctx.session.user.id, mailCacheLogicalKey)
    try {
      const updated = await mailConfig(props.ctx)
      if (!props.ctx.signal.aborted) config.value = updated
    } catch {
      // Keep confirmation visible even if refreshing last_test fails transiently.
    }
  } catch (cause) {
    if (props.ctx.signal.aborted) return
    const status =
      typeof cause === 'object' && cause !== null && 'status' in cause ? Number(cause.status) : undefined
    queueFeedback.value = {
      tone: 'destructive',
      text:
        adminFailure(cause) === 'denied'
          ? 'Keine Berechtigung für diesen Verbindungstest.'
          : status === 400
            ? 'Verbindungstest nicht möglich. Prüfe, ob das Protokoll aktiviert und vollständig konfiguriert ist.'
            : 'Verbindungstest konnte nicht eingereiht werden. Bitte versuche es später erneut.',
    }
  } finally {
    if (!props.ctx.signal.aborted) queueBusy.value = undefined
  }
}

function openRetry(item: Delivery) {
  retry.value = item
  retryEmail.value = item.kind === 'invitation' ? (item.recipient ?? '') : ''
  retryEmailError.value = ''
}

async function confirm() {
  if (
    busy.value ||
    editSaving.value ||
    bulkBusy.value ||
    queueBusy.value ||
    (!retry.value && !protocol.value)
  )
    return
  let correctedInvitationEmail: string | undefined
  if (retry.value?.kind === 'invitation') {
    const normalizedOriginal = (retry.value.recipient ?? '').trim().toLowerCase()
    const candidate = retryEmail.value.trim().toLowerCase()
    const parsedEmail = z.email().max(254).safeParse(candidate)
    if (!parsedEmail.success) {
      retryEmailError.value = 'Bitte gib eine gültige E-Mail-Adresse ein.'
      return
    }
    if (parsedEmail.data !== normalizedOriginal) {
      correctedInvitationEmail = parsedEmail.data
    }
  }
  busy.value = true
  message.value = ''
  queueFeedback.value = undefined
  try {
    if (protocol.value) {
      const result = await testMail(props.ctx, protocol.value, sendToSelf.value)
      message.value =
        (sendToSelf.value ? 'Test-E-Mail · ' : 'Verbindungstest · ') +
        labels[result.status] +
        (result.error_code ? ' · ' + result.error_code : '')
      messageTone.value =
        result.status === 'succeeded' ? 'success' : result.status === 'failed' ? 'destructive' : 'info'
    } else if (retry.value) {
      const row = retry.value
      const signature = correctedInvitationEmail
        ? [row.kind, row.id, row.failed_at, row.recipient, correctedInvitationEmail].join('|')
        : [row.kind, row.id, row.failed_at, row.recipient].join('|')
      const key = keys.get(signature) ?? safeRandomUuid()
      keys.set(signature, key)
      let result: string
      if (correctedInvitationEmail) {
        if (!mayRetry(props.ctx, row)) throw new Error('denied')
        const snapshot = await failures(props.ctx)
        const fresh = snapshot.find((item) => item.id === row.id && item.kind === row.kind)
        if (
          !fresh ||
          !mayRetry(props.ctx, fresh) ||
          fresh.failed_at !== row.failed_at ||
          fresh.recipient !== row.recipient
        )
          throw new Error('changed')
        await assertCurrent(props.ctx.client, props.ctx.session)
        props.ctx.signal.throwIfAborted()
        const endpoint =
          (props.ctx.academy ? 'accounts/v1/academy/invitations/' : 'accounts/v1/invitations/') +
          row.id +
          '/retry'
        const { data, error: invokeError } = await props.ctx.client.functions.invoke(endpoint, {
          method: 'POST',
          signal: props.ctx.signal,
          headers: { Authorization: 'Bearer ' + props.ctx.session.access_token },
          body: {
            email: correctedInvitationEmail,
            idempotency_key: key,
          },
        })
        props.ctx.signal.throwIfAborted()
        if (invokeError) throw invokeError
        await assertCurrent(props.ctx.client, props.ctx.session)
        result = z
          .object({ status: z.enum(['sent', 'already_sent', 'created', 'in_progress']) })
          .parse(data).status
      } else {
        result = await retryDelivery(props.ctx, row, key)
      }
      message.value =
        result === 'in_progress' || result === 'queued' ? 'Versand wird verarbeitet.' : 'Versand bestätigt.'
      messageTone.value = 'success'
    }
  } catch {
    message.value = 'Nicht bestätigt. Prüfe den aktuellen Zustellstatus vor einem weiteren Versuch.'
    messageTone.value = 'destructive'
  }
  if (!props.ctx.signal.aborted) await load({ keepFeedback: true, force: true })
}

async function runBulkRetry() {
  const targets = [...selectedRetryable.value]
  if (!targets.length || busy.value || editSaving.value || bulkBusy.value || queueBusy.value) return
  bulkBusy.value = true
  message.value = ''
  queueFeedback.value = undefined
  let ok = 0
  let errCount = 0
  try {
    const freshFailures = await failures(props.ctx)
    if (props.ctx.signal.aborted) return
    for (const row of targets) {
      if (props.ctx.signal.aborted) return
      const signature = [row.kind, row.id, row.failed_at, row.recipient].join('|')
      const key = keys.get(signature) ?? safeRandomUuid()
      keys.set(signature, key)
      try {
        await retryDelivery(props.ctx, row, key, freshFailures)
        ok++
      } catch {
        errCount++
      }
    }
    if (props.ctx.signal.aborted) return
    if (errCount > 0) {
      message.value = ok
        ? `${ok} Zustellung(en) erneut angefordert, ${errCount} fehlgeschlagen.`
        : `${errCount} Zustellung(en) konnten nicht erneut angefordert werden.`
      messageTone.value = 'destructive'
    } else {
      message.value = `${ok} Zustellung(en) erneut angefordert.`
      messageTone.value = 'success'
    }
    await load({ keepFeedback: true, force: true })
  } catch {
    if (!props.ctx.signal.aborted) {
      message.value = 'Aktueller Zustellstatus konnte nicht geladen werden. Bitte später erneut versuchen.'
      messageTone.value = 'destructive'
    }
  } finally {
    if (!props.ctx.signal.aborted) bulkBusy.value = false
  }
}

function cancel() {
  sendToSelf.value = false
  retry.value = undefined
  retryEmail.value = ''
  retryEmailError.value = ''
  protocol.value = undefined
}
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="peach"
      compact
      title="E-Mail und Zustellung"
      description="Versandserver prüfen, Einstellungen anpassen und Zustellprobleme einsehen."
    >
      <template v-if="config && !error" #actions>
        <UButton
          type="button"
          color="primary"
          variant="soft"
          class="rounded-full"
          :disabled="busy || editSaving || bulkBusy || !!queueBusy"
          @click="load({ force: true })"
          >Aktualisieren</UButton
        >
        <UButton
          v-if="!readOnly"
          type="button"
          color="primary"
          variant="solid"
          class="rounded-full"
          :disabled="busy || editSaving || bulkBusy || !!queueBusy || !!protocol || !!retry"
          @click="((editing = true), (queueFeedback = undefined))"
          >Einstellungen bearbeiten</UButton
        >
      </template>
    </PageHeader>
    <UAlert
      v-if="message"
      :color="messageTone === 'destructive' ? 'error' : messageTone"
      variant="subtle"
      :role="messageTone === 'destructive' ? 'alert' : 'status'"
      :description="message"
    />
    <UAlert
      v-if="queueFeedback"
      :color="queueFeedback.tone === 'destructive' ? 'error' : queueFeedback.tone"
      variant="subtle"
      :role="queueFeedback.tone === 'destructive' ? 'alert' : 'status'"
      :description="queueFeedback.text"
    />
    <AsyncState v-if="error" :state="error" @retry="load({ force: true })" />
    <AsyncState v-else-if="!config" state="loading" variant="cards" :count="2" />
    <template v-else>
      <UCard
        v-if="runtime"
        :class="portalCardClass({ accent: 'blue', surface: 'tinted' })"
        :ui="{ body: 'p-4 text-sm' }"
      >
        Relay {{ runtime.relay_configured ? 'konfiguriert' : 'nicht konfiguriert' }} · Einladungen
        {{ runtime.invitations_enabled ? 'aktiv' : 'inaktiv' }}
      </UCard>
      <UAlert
        v-else
        color="warning"
        variant="subtle"
        role="status"
        description="Versandstatus nicht verfügbar."
      />
      <div class="grid min-w-0 gap-3 md:grid-cols-2">
        <UCard
          v-for="name in protocols"
          :key="name"
          :class="portalCardClass({ accent: 'lilac' })"
          :ui="{ body: 'grid min-w-0 gap-2 p-4 text-sm wrap-anywhere' }"
        >
          <strong class="font-display text-base font-semibold"
            >{{ name.toUpperCase() }} · {{ config[name].enabled ? 'Aktiv' : 'Inaktiv' }}</strong
          >
          <p v-if="config[name].host" class="tabular-nums">
            {{ config[name].host }} · {{ config[name].port }} · {{ config[name].security }}
          </p>
          <p class="text-muted">
            Zugangsdaten {{ config[name].credentials_configured ? 'hinterlegt' : 'fehlen' }}
          </p>
          <p v-if="config[name].last_test" class="text-muted tabular-nums">
            Letzter Test: {{ labels[config[name].last_test.status] }} ·
            {{ formatDateTimeDe(config[name].last_test.created_at) }}
            {{ config[name].last_test.error_code }}
          </p>
          <p v-if="!readOnly" class="text-xs text-muted">
            Hintergrundprüfung reiht einen Worker-Test ein; Sofortprüfung und Test-E-Mail laufen direkt.
          </p>
          <div v-if="!readOnly" class="flex flex-wrap gap-2">
            <UButton
              type="button"
              color="primary"
              variant="soft"
              size="sm"
              class="rounded-full"
              :disabled="
                !config[name].enabled ||
                !config[name].credentials_configured ||
                busy ||
                bulkBusy ||
                !!queueBusy ||
                !!protocol ||
                !!retry
              "
              @click="queueConnectionTest(name)"
              >{{ queueBusy === name ? 'Wird eingereiht …' : 'Hintergrundtest' }}</UButton
            >
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              :disabled="!config[name].enabled || busy || bulkBusy || !!queueBusy || !!protocol || !!retry"
              @click="protocol = name"
              >Sofort prüfen</UButton
            >
            <UButton
              v-if="name === 'smtp'"
              type="button"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
              :disabled="!config[name].enabled || busy || bulkBusy || !!queueBusy || !!protocol || !!retry"
              @click="((protocol = name), (sendToSelf = true))"
              >Test-E-Mail senden</UButton
            >
          </div>
        </UCard>
      </div>
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap items-center gap-2">
          <h3 class="font-display text-lg font-semibold tracking-tight">Zustellprobleme</h3>
          <UBadge v-if="isInvitationQueryActive && kindFilter === 'invitation'" color="info" variant="subtle">
            Filter: Einladungen
          </UBadge>
          <UButton
            v-if="kindFilter !== 'all' || isInvitationQueryActive"
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            icon="i-lucide-x"
            class="rounded-full"
            @click="clearKindFilter"
          >
            Filter aufheben
          </UButton>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <SearchField
            v-model="failureSearch"
            class="w-full sm:w-56"
            label="Zustellprobleme durchsuchen"
            placeholder="Empfänger oder Fehlercode"
          />
          <USelect
            v-model="kindFilter"
            :items="kindFilterItems"
            value-key="value"
            label-key="label"
            class="w-full sm:w-48"
            aria-label="Zustellprobleme filtern"
          />
          <UButton
            v-if="visibleFailures.length"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="busy || bulkBusy"
            @click="exportFailuresCsv"
          >
            CSV{{ selectedVisible.length ? ` (${selectedVisible.length})` : '' }}
          </UButton>
          <UButton
            v-if="visibleFailures.length"
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            :disabled="busy || bulkBusy"
            @click="exportFailuresJson"
          >
            JSON{{ selectedVisible.length ? ` (${selectedVisible.length})` : '' }}
          </UButton>
        </div>
      </div>
      <div
        v-if="visibleFailures.length"
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
      >
        <span class="font-medium tabular-nums">{{ selectedVisible.length }} ausgewählt</span>
        <UButton
          v-if="!allSelected"
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy || bulkBusy"
          @click="selectAllVisible"
        >
          Alle auswählen
        </UButton>
        <UButton
          v-if="retryableVisible.length && selectedRetryable.length < retryableVisible.length"
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy || bulkBusy"
          @click="selectAllRetryable"
        >
          Alle wiederholbaren auswählen
        </UButton>
        <UButton
          v-if="selectedVisible.length"
          type="button"
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="busy || bulkBusy"
          @click="clearSelection"
        >
          Auswahl aufheben
        </UButton>
        <UButton
          v-if="selectedRetryable.length"
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy || bulkBusy || !!protocol || !!retry"
          @click="runBulkRetry"
        >
          {{ bulkBusy ? 'Wird erneut gesendet …' : `Auswahl erneut senden (${selectedRetryable.length})` }}
        </UButton>
      </div>
      <AsyncState v-if="!failed" state="unavailable" @retry="load({ force: true })" />
      <template v-else>
        <p v-if="!visibleFailures.length" class="text-sm text-muted">Keine Zustellprobleme gemeldet.</p>
        <UCard
          v-for="item in visibleFailures"
          :key="deliveryKey(item)"
          :class="['list-row-virtual', portalCardClass({ accent: 'pink' })]"
          :ui="{ body: 'grid min-w-0 gap-2 p-4 text-sm wrap-anywhere' }"
        >
          <div class="flex flex-wrap items-start gap-2.5">
            <UCheckbox
              :model-value="selectedKeys.has(deliveryKey(item))"
              :disabled="busy || bulkBusy"
              :aria-label="'Zustellung auswählen: ' + (item.recipient || 'Kursnachricht')"
              class="mt-0.5 shrink-0"
              @update:model-value="toggleSelect(item)"
            />
            <div class="grid min-w-0 flex-1 gap-1">
              <strong
                >{{ item.kind === 'invitation' ? 'Einladung' : 'Kursnachricht' }} ·
                {{ item.status === 'uncertain' ? 'Zustellung unklar' : 'Fehlgeschlagen' }}</strong
              >
              <p class="tabular-nums">
                {{ item.recipient }} · {{ formatDateTimeDe(item.failed_at) }} {{ item.error_code }}
              </p>
            </div>
          </div>
          <UButton
            v-if="mayRetry(ctx, item)"
            type="button"
            color="neutral"
            variant="outline"
            class="justify-self-start rounded-full"
            :disabled="!!protocol || !!retry || busy || bulkBusy"
            @click="openRetry(item)"
            >Zustellung erneut anfordern</UButton
          >
        </UCard>
      </template>
    </template>
    <ConfirmDialog
      :open="Boolean(protocol || retry)"
      :title="
        protocol
          ? sendToSelf
            ? 'Test-E-Mail senden?'
            : protocol.toUpperCase() + '-Verbindung prüfen?'
          : 'Zustellung erneut anfordern?'
      "
      :description="
        protocol
          ? sendToSelf
            ? 'Test-E-Mail an dein Konto senden?'
            : 'Sofortigen Verbindungstest für ' + protocol.toUpperCase() + ' ausführen?'
          : 'Zustellung erneut anfordern für ' + (retry?.recipient || 'Kursbenachrichtigung') + '?'
      "
      :busy="busy || bulkBusy"
      @update:open="!$event && cancel()"
      @confirm="confirm"
    >
      <div v-if="retry?.kind === 'invitation'" class="grid gap-1.5">
        <UFormField label="Empfängeradresse" name="retry-email" :error="retryEmailError || undefined">
          <UInput
            v-model="retryEmail"
            type="email"
            maxlength="254"
            autocomplete="off"
            :disabled="busy || bulkBusy"
            placeholder="korrigierte@adresse.de"
            class="w-full"
            @update:model-value="retryEmailError = ''"
          />
        </UFormField>
        <p class="text-xs text-muted">
          Bei Bedarf kannst du die E-Mail-Adresse korrigieren, bevor die Einladung erneut versendet wird.
        </p>
      </div>
    </ConfirmDialog>
    <UModal
      :open="editing && Boolean(config)"
      :dismissible="!busy && !editSaving"
      :close="!busy && !editSaving"
      title="E-Mail-Einstellungen bearbeiten"
      description="SMTP- und IMAP-Zugangsdaten sowie Verschlüsselung konfigurieren."
      :ui="{
        content: 'max-h-[92dvh] w-[min(56rem,calc(100%-2rem))] max-w-none',
        body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain',
      }"
      @update:open="!$event && !busy && !editSaving && (editing = false)"
    >
      <template #body>
        <AdminMailEdit
          v-if="editing && config"
          :config="config"
          :ctx="ctx"
          @busy="editSaving = $event"
          @close="!editSaving && (editing = false)"
          @saved="onSaved"
        />
      </template>
    </UModal>
  </section>
</template>
