import { computed, ref, shallowRef, watch } from 'vue'
import { z } from 'zod'
import type { AdminContext } from '~/lib/admin'
import { adminFailure } from '~/lib/admin'
import {
  availableProtocols,
  failures,
  mailConfig,
  mailRuntime,
  mayRetry,
  retryDelivery,
  testMail,
  type Delivery,
  type MailConfig,
  type MailRuntime,
  type Protocol,
} from '~/lib/admin-mail'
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

export type MailKindFilter = 'all' | 'invitation' | 'course'

export const MAIL_STATUS_LABELS = {
  pending: 'Wartet',
  running: 'Läuft',
  succeeded: 'Erfolgreich',
  failed: 'Fehlgeschlagen',
} as const

export const MAIL_KIND_FILTER_ITEMS: Array<{ label: string; value: MailKindFilter }> = [
  { label: 'Alle Typen', value: 'all' },
  { label: 'Einladungen', value: 'invitation' },
  { label: 'Kursnachrichten', value: 'course' },
]

type MailSnapshot = {
  config: MailConfig
  runtime: MailRuntime | undefined
  failed: Delivery[] | undefined
}

const MAIL_CACHE_TTL_MS = 20_000

export const mailDeliveryKey = (item: Delivery) => `${item.kind}:${item.id}`

export function useAdminMail(options: {
  ctx: AdminContext
  initialKind: MailKindFilter
  onClearRouteKind: () => void
}) {
  const { ctx } = options
  const protocols = availableProtocols(ctx)
  const readOnly = ctx.academy?.writable === false
  const mailCacheLogicalKey = ctx.academy
    ? `admin-mail:academy:${ctx.academy.installationId}`
    : `admin-mail:internal:${ctx.permissions.join(',')}`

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
  const kindFilter = ref<MailKindFilter>(options.initialKind)
  const selectedKeys = shallowRef<ReadonlySet<string>>(new Set())
  const keys = new Map<string, string>()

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
  const retryableVisible = computed(() => visibleFailures.value.filter((item) => mayRetry(ctx, item)))
  const selectedVisible = computed(() =>
    visibleFailures.value.filter((item) => selectedKeys.value.has(mailDeliveryKey(item))),
  )
  const selectedRetryable = computed(() =>
    retryableVisible.value.filter((item) => selectedKeys.value.has(mailDeliveryKey(item))),
  )
  const allSelected = computed(
    () =>
      visibleFailures.value.length > 0 &&
      visibleFailures.value.every((item) => selectedKeys.value.has(mailDeliveryKey(item))),
  )

  watch([kindFilter, failureSearch], () => {
    const valid = new Set(visibleFailures.value.map(mailDeliveryKey))
    const next = new Set([...selectedKeys.value].filter((k) => valid.has(k)))
    if (next.size !== selectedKeys.value.size) selectedKeys.value = next
  })

  function clearKindFilter() {
    kindFilter.value = 'all'
    options.onClearRouteKind()
  }

  function toggleSelect(item: Delivery) {
    const k = mailDeliveryKey(item)
    const next = new Set(selectedKeys.value)
    if (next.has(k)) next.delete(k)
    else next.add(k)
    selectedKeys.value = next
  }

  function selectAllVisible() {
    selectedKeys.value = new Set(visibleFailures.value.map(mailDeliveryKey))
  }

  function selectAllRetryable() {
    selectedKeys.value = new Set(retryableVisible.value.map(mailDeliveryKey))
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
        mayRetry(ctx, item) ? 'Ja' : 'Nein',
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
              failures: selectedRows.map((item) => ({ ...item, retryable: mayRetry(ctx, item) })),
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
    return portalDomainKey(ctx.session.user.id, mailCacheLogicalKey)
  }

  async function fetchMailSnapshot(signal: AbortSignal): Promise<MailSnapshot> {
    const scoped = { ...ctx, signal }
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

  async function load(loadOptions?: { keepFeedback?: boolean; force?: boolean }) {
    const force = loadOptions?.force ?? false
    const entryKey = mailEntryKey()
    editing.value = false
    editSaving.value = false
    error.value = undefined
    retry.value = undefined
    retryEmail.value = ''
    retryEmailError.value = ''
    protocol.value = undefined
    sendToSelf.value = false
    if (!loadOptions?.keepFeedback) {
      queueFeedback.value = undefined
    }
    clearSelection()
    if (force) {
      invalidatePortalQueriesForUser(ctx.session.user.id, mailCacheLogicalKey)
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
          if (ctx.signal.aborted) return
          applySnapshot(fresh)
        },
        ctx.signal,
      )
      if (ctx.signal.aborted) return
      applySnapshot(snapshot)
    } catch (cause) {
      if (!ctx.signal.aborted && !config.value) error.value = adminFailure(cause)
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
      (ctx.academy && target !== 'smtp')
    )
      return
    queueBusy.value = target
    queueFeedback.value = undefined
    message.value = ''
    try {
      const raw = await scopedRpc(ctx, 'queue_mail_connection_test', { p_protocol: target })
      if (ctx.signal.aborted) return
      const ticket = z.string().min(1).safeParse(raw)
      queueFeedback.value = {
        tone: 'success',
        text: ticket.success
          ? `${target.toUpperCase()}-Verbindungstest eingereiht (Ticket ${ticket.data}). Der Status wird unter „Letzter Test“ aktualisiert.`
          : `${target.toUpperCase()}-Verbindungstest wurde eingereiht. Der Status wird unter „Letzter Test“ aktualisiert.`,
      }
      invalidatePortalQueriesForUser(ctx.session.user.id, mailCacheLogicalKey)
      try {
        const updated = await mailConfig(ctx)
        if (!ctx.signal.aborted) config.value = updated
      } catch {
        // Keep confirmation visible even if refreshing last_test fails transiently.
      }
    } catch (cause) {
      if (ctx.signal.aborted) return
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
      if (!ctx.signal.aborted) queueBusy.value = undefined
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
        const result = await testMail(ctx, protocol.value, sendToSelf.value)
        message.value =
          (sendToSelf.value ? 'Test-E-Mail · ' : 'Verbindungstest · ') +
          MAIL_STATUS_LABELS[result.status] +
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
          if (!mayRetry(ctx, row)) throw new Error('denied')
          const snapshot = await failures(ctx)
          const fresh = snapshot.find((item) => item.id === row.id && item.kind === row.kind)
          if (
            !fresh ||
            !mayRetry(ctx, fresh) ||
            fresh.failed_at !== row.failed_at ||
            fresh.recipient !== row.recipient
          )
            throw new Error('changed')
          await assertCurrent(ctx.client, ctx.session)
          ctx.signal.throwIfAborted()
          const endpoint =
            (ctx.academy ? 'accounts/v1/academy/invitations/' : 'accounts/v1/invitations/') +
            row.id +
            '/retry'
          const { data, error: invokeError } = await ctx.client.functions.invoke(endpoint, {
            method: 'POST',
            signal: ctx.signal,
            headers: { Authorization: 'Bearer ' + ctx.session.access_token },
            body: {
              email: correctedInvitationEmail,
              idempotency_key: key,
            },
          })
          ctx.signal.throwIfAborted()
          if (invokeError) throw invokeError
          await assertCurrent(ctx.client, ctx.session)
          result = z
            .object({ status: z.enum(['sent', 'already_sent', 'created', 'in_progress']) })
            .parse(data).status
        } else {
          result = await retryDelivery(ctx, row, key)
        }
        message.value =
          result === 'in_progress' || result === 'queued' ? 'Versand wird verarbeitet.' : 'Versand bestätigt.'
        messageTone.value = 'success'
      }
      if (!ctx.signal.aborted) await load({ keepFeedback: true, force: true })
    } catch {
      if (!ctx.signal.aborted) {
        message.value = 'Nicht bestätigt. Prüfe den aktuellen Zustellstatus vor einem weiteren Versuch.'
        messageTone.value = 'destructive'
      }
    } finally {
      if (!ctx.signal.aborted) busy.value = false
    }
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
      const freshFailures = await failures(ctx)
      if (ctx.signal.aborted) return
      for (const row of targets) {
        if (ctx.signal.aborted) return
        const signature = [row.kind, row.id, row.failed_at, row.recipient].join('|')
        const key = keys.get(signature) ?? safeRandomUuid()
        keys.set(signature, key)
        try {
          await retryDelivery(ctx, row, key, freshFailures)
          ok++
        } catch {
          errCount++
        }
      }
      if (ctx.signal.aborted) return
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
      if (!ctx.signal.aborted) {
        message.value = 'Aktueller Zustellstatus konnte nicht geladen werden. Bitte später erneut versuchen.'
        messageTone.value = 'destructive'
      }
    } finally {
      if (!ctx.signal.aborted) bulkBusy.value = false
    }
  }

  function cancel() {
    sendToSelf.value = false
    retry.value = undefined
    retryEmail.value = ''
    retryEmailError.value = ''
    protocol.value = undefined
  }

  return {
    protocols,
    readOnly,
    config,
    runtime,
    failed,
    error,
    editing,
    editSaving,
    busy,
    bulkBusy,
    queueBusy,
    queueFeedback,
    message,
    messageTone,
    retry,
    retryEmail,
    retryEmailError,
    protocol,
    sendToSelf,
    failureSearch,
    kindFilter,
    selectedKeys,
    visibleFailures,
    retryableVisible,
    selectedVisible,
    selectedRetryable,
    allSelected,
    clearKindFilter,
    toggleSelect,
    selectAllVisible,
    selectAllRetryable,
    clearSelection,
    exportFailuresCsv,
    exportFailuresJson,
    load,
    onSaved,
    queueConnectionTest,
    openRetry,
    confirm,
    runBulkRetry,
    cancel,
  }
}
