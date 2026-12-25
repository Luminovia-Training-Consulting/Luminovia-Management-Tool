<script setup lang="ts">
import { useRouter, useRuntimeConfig } from '#app'
import type { DropdownMenuItem } from '#ui/types'
import { computed, defineAsyncComponent, onMounted, onUnmounted, ref, shallowRef } from 'vue'
import { abortSignalAny, abortSignalTimeout } from '~/lib/abort-signal'
import { adminFailure } from '~/lib/admin'
import { downloadCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { formatDateTimeDe } from '~/lib/format-cache'
import { invalidateDomainQueries } from '~/lib/query-client'
import { safeRandomUuid } from '~/lib/random-uuid'
import { portalCardClass } from '~/lib/tones'
import {
  ticket,
  ticketDraft,
  availableStatusTargets,
  actions,
  categories,
  priorities,
  states,
  relations,
  permittedActions,
  supportFailure,
  updateTicket,
  type Action,
  type Desk,
  type SupportTicket,
  type TicketEdit,
} from '~/lib/support'
import { uploadDocument } from '~/lib/document-upload'
import { documentEndpoint, downloadTicketAttachment } from '~/lib/document-download'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SupportTicketHistory, { type AttachmentPreview } from '~/components/molecules/SupportTicketHistory.vue'

const SupportTicketActionForm = defineAsyncComponent(
  () => import('~/components/organisms/SupportTicketActionForm.vue'),
)

const props = defineProps<{ ctx: Desk; id: string }>()
const config = useRuntimeConfig().public
const router = useRouter()
const ctrl = new AbortController()
const getCtx = (): Desk => ({
  ...props.ctx,
  signal: abortSignalAny([ctrl.signal, props.ctx.signal]),
})
const current = shallowRef<SupportTicket>()
const reviewed = shallowRef<SupportTicket>()
const action = ref<Action>()
const edit = ref<TicketEdit>()
const busy = ref(false)
const loading = ref(false)
const changed = ref(false)
const error = ref<'unavailable' | 'denied'>()
const message = ref('')
const messageTone = ref<'info' | 'success' | 'warning' | 'error'>('info')
const file = shallowRef<File>()
const preview = shallowRef<AttachmentPreview>()
const previewLoadingId = ref('')
const copiedKey = ref<'id' | 'link' | ''>('')
let copyTimer: ReturnType<typeof setTimeout> | undefined
let polling = false
let transferId = ''
let documentId: string | undefined
const keys = new Map<string, string>()
const stale = computed(
  () => changed.value || (!!reviewed.value && reviewed.value.version !== current.value?.version),
)
const hasActiveDraft = computed(() => {
  if (!action.value || !edit.value) return false
  if (action.value === 'attach') return Boolean(file.value)
  if (action.value === 'reply' || action.value === 'internal_note') {
    return edit.value.body.trim().length > 0
  }
  if (action.value === 'status' || action.value === 'reopen' || action.value === 'delete') {
    return edit.value.reason.trim().length > 0
  }
  return true
})

function isConflictError(cause: unknown): boolean {
  if (typeof cause !== 'object' || cause === null) return false
  const code = 'code' in cause ? String(cause.code ?? '') : ''
  const status = 'status' in cause ? Number(cause.status) : Number.NaN
  return code === 'PT409' || code === '40001' || status === 409
}

const availableActions = computed(() => (current.value ? permittedActions(getCtx(), current.value) : []))
const primaryActions = computed(() => {
  const list = availableActions.value
  if (list.length <= 2) return list
  return list.filter((name) => name === 'reply' || name === 'attach' || name === 'reopen')
})
const secondaryMenuItems = computed<DropdownMenuItem[][]>(() => {
  const list = availableActions.value
  if (list.length <= 2) return []
  const filtered = list.filter((name) => !primaryActions.value.includes(name))
  const regular: DropdownMenuItem[] = filtered
    .filter((name) => name !== 'delete')
    .map((name) => ({
      label: actions[name],
      onSelect: () => start(name),
    }))
  const destructive: DropdownMenuItem[] = filtered
    .filter((name) => name === 'delete')
    .map((name) => ({
      label: actions[name],
      color: 'error',
      onSelect: () => start(name),
    }))
  return [regular, destructive].filter((group) => group.length > 0)
})

function closePreview() {
  if (preview.value?.url) URL.revokeObjectURL(preview.value.url)
  preview.value = undefined
}

function close() {
  reviewed.value = edit.value = action.value = file.value = undefined
  changed.value = false
  message.value = ''
  messageTone.value = 'info'
  documentId = undefined
}

function start(value: Action) {
  if (!current.value || busy.value) return
  close()
  action.value = value
  reviewed.value = current.value
  edit.value = ticketDraft(current.value)
}

function rebaseDraft() {
  if (!current.value || !action.value || !edit.value || busy.value) return
  const latest = current.value
  const op = action.value
  const prev = edit.value
  if (!permittedActions(getCtx(), latest).includes(op)) {
    messageTone.value = 'warning'
    message.value =
      'Diese Aktion ist auf dem aktuellen Ticketstand nicht mehr verfügbar. Bitte sichere deinen Entwurf vor dem Schließen.'
    return
  }
  const base = ticketDraft(latest)
  if (op === 'reply' || op === 'internal_note') {
    edit.value = { ...base, body: prev.body }
  } else if (op === 'status') {
    const keepStatus = availableStatusTargets(getCtx(), latest).some((item) => item.status === prev.status)
    edit.value = {
      ...base,
      status: keepStatus ? prev.status : base.status,
      reason: prev.reason,
    }
  } else if (op === 'reopen' || op === 'delete') {
    edit.value = { ...base, reason: prev.reason }
  } else if (op === 'assign') {
    edit.value = { ...base, assignee: prev.assignee }
  } else if (op === 'priority') {
    edit.value = { ...base, priority: prev.priority }
  } else if (op === 'links') {
    edit.value = {
      ...base,
      course_run_id: prev.course_run_id,
      claim_id: prev.claim_id,
      organisation_id: prev.organisation_id,
    }
  } else if (op === 'attach') {
    edit.value = { ...base, internal: prev.internal }
  }
  reviewed.value = latest
  changed.value = false
  messageTone.value = 'info'
  message.value = `Entwurf auf den aktuellen Stand (Version ${latest.version}) übernommen. Bitte prüfen und erneut senden.`
}

function select(value: File) {
  file.value = value
  documentId = undefined
  transferId = safeRandomUuid()
}

async function copyText(kind: 'id' | 'link') {
  if (typeof window === 'undefined' || !navigator.clipboard?.writeText) return
  const basePath = props.ctx.staff ? '/admin/platform/support/' : '/support/'
  const value = kind === 'id' ? props.id : new URL(basePath + props.id, window.location.origin).toString()
  try {
    await navigator.clipboard.writeText(value)
    copiedKey.value = kind
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      copiedKey.value = ''
    }, 2000)
  } catch {
    /* Clipboard access may be denied in restricted browser contexts. */
  }
}

function exportCsv() {
  const row = current.value
  if (!row) return
  const rows: (readonly unknown[])[] = [
    [formatDateTimeDe(row.created_at), row.requester_name, 'Anfrage', row.description],
    ...row.messages.map((entry) => [
      formatDateTimeDe(entry.created_at),
      entry.author_name,
      entry.internal ? 'Interne Notiz' : 'Nachricht',
      entry.body,
    ]),
  ]
  downloadCsv(`support-ticket-${row.id.slice(0, 8)}.csv`, ['Zeitpunkt', 'Autor', 'Typ', 'Inhalt'], rows)
}

function exportJson() {
  const row = current.value
  if (!row) return
  const payload = {
    id: row.id,
    title: row.title,
    status: row.status,
    status_label: states[row.status],
    priority: row.priority,
    priority_label: priorities[row.priority],
    category: row.category,
    category_label: categories[row.category],
    requester_name: row.requester_name,
    assigned_name: row.assigned_name,
    version: row.version,
    created_at: row.created_at,
    updated_at: row.updated_at,
    description: row.description,
    messages: row.messages,
    attachments: row.attachments.map((item) => ({
      id: item.id,
      name: item.name,
      internal: item.internal,
    })),
    events: row.events,
  }
  saveBlob(
    new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json;charset=utf-8' }),
    `support-ticket-${row.id.slice(0, 8)}.json`,
  )
}

async function load(silent = false) {
  const ctx = getCtx()
  if (busy.value || loading.value || polling || ctx.signal.aborted) return
  if (silent) polling = true
  else {
    loading.value = true
    error.value = undefined
  }
  try {
    const fresh = await ticket(ctx, props.id)
    if (!ctx.signal.aborted) current.value = fresh
  } catch (cause) {
    if (ctx.signal.aborted) return
    if (cause instanceof Error && cause.message === 'staff_link') {
      await router.replace('/admin/platform/support/' + props.id)
      return
    }
    if (!silent) {
      const kind = adminFailure(cause)
      if (kind === 'denied' || !current.value) {
        current.value = undefined
        error.value = kind
      } else if (hasActiveDraft.value) {
        messageTone.value = 'warning'
        message.value = 'Aktualisierung fehlgeschlagen. Dein aktiver Entwurf bleibt erhalten.'
      } else {
        messageTone.value = 'error'
        message.value = 'Aktualisierung fehlgeschlagen. Bitte versuche es erneut.'
      }
    }
  } finally {
    if (silent) polling = false
    else loading.value = false
  }
}

function refresh() {
  if (document.visibilityState === 'visible') void load(true)
}

let timer: number
onMounted(() => {
  void load(false)
  timer = window.setInterval(refresh, 30000)
  document.addEventListener('visibilitychange', refresh)
})
onUnmounted(() => {
  clearTimeout(copyTimer)
  closePreview()
  ctrl.abort()
  window.clearInterval(timer)
  document.removeEventListener('visibilitychange', refresh)
})

async function send() {
  const ctx = getCtx()
  const snapshot = reviewed.value
  const op = action.value
  const draft = edit.value
  if (!snapshot || !draft || !op || stale.value || busy.value || loading.value) return
  busy.value = true
  message.value = ''
  messageTone.value = 'info'
  try {
    if (op === 'attach') {
      if (!file.value) return
      if (!documentId)
        documentId = (
          await uploadDocument(
            ctx.client,
            ctx.session,
            config,
            { scope: 'personal', kind: 'material' },
            file.value,
            transferId,
            ctx.signal,
          )
        ).id
    }
    await updateTicket(ctx, snapshot, op, draft, keys, documentId)
    if (ctx.signal.aborted) return
    invalidateDomainQueries('support:')
    if (op === 'delete') {
      close()
      await router.replace('/admin/platform/support')
      return
    }
    close()
    messageTone.value = 'success'
    message.value = 'Ticket aktualisiert.'
  } catch (cause) {
    if (ctx.signal.aborted) return
    const conflict = isConflictError(cause)
    changed.value = conflict
    messageTone.value = conflict ? 'warning' : 'error'
    message.value = conflict
      ? 'Das Ticket wurde inzwischen geändert. Du kannst deinen Entwurf auf die neue Version übernehmen.'
      : supportFailure(cause)
  } finally {
    busy.value = false
  }
  await load(false)
}

async function openPreview(item: SupportTicket['attachments'][number]) {
  const ctx = getCtx()
  if (busy.value || loading.value || previewLoadingId.value) return
  if (preview.value?.id === item.id) {
    closePreview()
    return
  }
  previewLoadingId.value = item.id
  message.value = ''
  messageTone.value = 'info'
  closePreview()
  try {
    const fresh = await ticket(ctx, props.id)
    const match = fresh.attachments.find((row) => row.id === item.id)
    if (
      !match ||
      match.document_id !== item.document_id ||
      match.version_id !== item.version_id ||
      match.internal !== item.internal
    )
      throw new Error('changed')
    const endpoint = documentEndpoint(config.supabaseUrl)
    const response = await fetch(endpoint, {
      method: 'POST',
      cache: 'no-store',
      credentials: 'omit',
      redirect: 'error',
      signal: abortSignalAny([ctx.signal, abortSignalTimeout(60_000)]),
      headers: {
        Authorization: 'Bearer ' + ctx.session.access_token,
        apikey: config.supabasePublishableKey,
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({
        action: 'download',
        id: match.document_id,
        version_id: match.version_id,
      }),
    })
    if (!response.ok || response.status !== 200 || !response.body) throw new Error('unavailable')
    const blob = await response.blob()
    if (ctx.signal.aborted) return
    const lower = match.name.toLowerCase()
    if (lower.endsWith('.txt')) {
      const text = (await blob.text()).slice(0, 100_000)
      preview.value = { id: match.id, name: match.name, kind: 'text', text }
    } else if (lower.endsWith('.pdf')) {
      const header = new Uint8Array(await blob.slice(0, 5).arrayBuffer())
      const isPdf =
        header.length === 5 &&
        header[0] === 0x25 &&
        header[1] === 0x50 &&
        header[2] === 0x44 &&
        header[3] === 0x46 &&
        header[4] === 0x2d
      if (!isPdf) {
        message.value = 'PDF-Vorschau nicht verfügbar (ungültiges Dateiformat). Bitte herunterladen.'
        return
      }
      if (typeof navigator !== 'undefined' && navigator.pdfViewerEnabled === false) {
        message.value = 'PDF-Vorschau wird von diesem Browser nicht unterstützt. Bitte herunterladen.'
        return
      }
      const pdfBlob = new Blob([blob], { type: 'application/pdf' })
      preview.value = {
        id: match.id,
        name: match.name,
        kind: 'pdf',
        url: URL.createObjectURL(pdfBlob),
      }
    } else {
      const mime = lower.endsWith('.png')
        ? 'image/png'
        : lower.endsWith('.webp')
          ? 'image/webp'
          : lower.endsWith('.jpg') || lower.endsWith('.jpeg')
            ? 'image/jpeg'
            : lower.endsWith('.gif')
              ? 'image/gif'
              : null
      if (!mime) {
        message.value = 'Für dieses Dateiformat ist keine Vorschau verfügbar. Bitte herunterladen.'
        return
      }
      const imageBlob = new Blob([blob], { type: mime })
      preview.value = {
        id: match.id,
        name: match.name,
        kind: 'image',
        url: URL.createObjectURL(imageBlob),
      }
    }
  } catch {
    if (!ctx.signal.aborted) message.value = 'Vorschau nicht verfügbar oder kein Zugriff.'
  } finally {
    if (!ctx.signal.aborted) previewLoadingId.value = ''
  }
}

async function download(item: SupportTicket['attachments'][number]) {
  const ctx = getCtx()
  if (busy.value || loading.value) return
  busy.value = true
  message.value = ''
  try {
    const fresh = await ticket(ctx, props.id)
    const match = fresh.attachments.find((row) => row.id === item.id)
    if (
      !match ||
      match.document_id !== item.document_id ||
      match.version_id !== item.version_id ||
      match.internal !== item.internal
    )
      throw new Error('changed')
    await downloadTicketAttachment({
      ...ctx,
      config,
      documentId: match.document_id,
      versionId: match.version_id,
      name: match.name,
    })
  } catch {
    message.value = 'Anhang nicht verfügbar oder kein Zugriff.'
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <AsyncState v-if="error" :state="error" @retry="load(false)" />
  <AsyncState v-else-if="!current" state="loading" />
  <div v-else class="grid min-w-0 max-w-4xl gap-4">
    <UCard
      :class="['wrap-anywhere', portalCardClass({ accent: 'pink' })]"
      :ui="{ body: 'grid min-w-0 gap-3 p-4 sm:p-5' }"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap gap-2">
          <UBadge
            :color="
              current.status === 'resolved'
                ? 'success'
                : current.status === 'closed'
                  ? 'neutral'
                  : current.status === 'waiting_for_user'
                    ? 'warning'
                    : current.status === 'in_progress'
                      ? 'info'
                      : 'primary'
            "
            :variant="current.status === 'closed' ? 'soft' : 'subtle'"
            >{{ states[current.status] }}</UBadge
          ><UBadge color="neutral" variant="soft">{{ priorities[current.priority] }}</UBadge><UBadge
            color="neutral"
            variant="outline"
            >{{ categories[current.category] }}</UBadge
          >
        </div>
        <div class="flex flex-wrap items-center gap-1">
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            :icon="copiedKey === 'id' ? 'i-lucide-check' : 'i-lucide-copy'"
            class="rounded-full"
            @click="copyText('id')"
          >
            {{ copiedKey === 'id' ? 'ID kopiert' : 'ID kopieren' }}
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="ghost"
            size="sm"
            :icon="copiedKey === 'link' ? 'i-lucide-check' : 'i-lucide-link-2'"
            class="rounded-full"
            @click="copyText('link')"
          >
            {{ copiedKey === 'link' ? 'Link kopiert' : 'Link kopieren' }}
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            @click="exportCsv"
          >
            CSV
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-download"
            class="rounded-full"
            @click="exportJson"
          >
            JSON
          </UButton>
        </div>
      </div>
      <h3 class="font-display text-lg font-semibold">{{ current.title }}</h3>
      <p class="text-sm text-muted tabular-nums">
        {{ current.requester_name }} · {{ formatDateTimeDe(current.created_at) }} ·
        {{ current.assigned_name || 'Nicht zugewiesen' }} · Version {{ current.version }}
      </p>
      <p class="whitespace-pre-wrap text-sm leading-relaxed">{{ current.description }}</p>
      <template v-for="[key, source, label] in relations" :key="key"
        ><p v-if="current[key]" class="text-sm">
          {{ label }} ·
          {{ props.ctx.context[source].find((item) => item.id === current?.[key])?.label || 'Verknüpft' }}
        </p></template
      >
      <div v-if="!action" class="flex flex-wrap items-center gap-2">
        <UButton
          v-for="name in primaryActions"
          :key="name"
          type="button"
          :color="name === 'reply' ? 'primary' : 'neutral'"
          :variant="name === 'reply' ? 'solid' : 'outline'"
          class="rounded-full"
          :disabled="busy || loading"
          @click="start(name)"
          >{{ actions[name] }}</UButton
        >
        <UDropdownMenu
          v-if="secondaryMenuItems.length"
          :items="secondaryMenuItems"
          :content="{ align: 'end', sideOffset: 6 }"
        >
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            icon="i-lucide-ellipsis"
            class="rounded-full"
            :disabled="busy || loading"
          >
            Weitere Aktionen
          </UButton>
        </UDropdownMenu>
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="busy || loading"
          @click="load(false)"
          >Aktualisieren</UButton
        >
      </div>
      <SupportTicketActionForm
        v-else-if="edit && reviewed"
        v-model:edit="edit"
        :action="action"
        :reviewed="reviewed"
        :context="props.ctx.context"
        :staff="props.ctx.staff"
        :is-admin="Boolean(props.ctx.isAdmin)"
        :busy="busy"
        :loading="loading"
        :stale="stale"
        :file="file"
        @select-file="select"
        @submit="send"
        @cancel="close"
      />
      <UAlert
        v-if="message || (stale && current && action)"
        :color="stale || changed ? 'warning' : messageTone"
        variant="subtle"
        :role="stale || changed || messageTone === 'success' || messageTone === 'info' ? 'status' : 'alert'"
        :title="
          message ||
          'Das Ticket wurde inzwischen aktualisiert. Du kannst deinen Entwurf auf die neue Version übernehmen.'
        "
      >
        <template v-if="stale && current && action && edit" #actions>
          <UButton
            v-if="reviewed && current.version !== reviewed.version"
            type="button"
            color="warning"
            variant="soft"
            size="xs"
            class="rounded-full"
            :disabled="busy || loading"
            @click="rebaseDraft"
          >
            Auf Version {{ current.version }} übernehmen
          </UButton>
          <UButton
            v-else
            type="button"
            color="warning"
            variant="soft"
            size="xs"
            class="rounded-full"
            :disabled="busy || loading"
            @click="load(false)"
          >
            Aktuellen Stand laden
          </UButton>
        </template>
      </UAlert>
    </UCard>
    <SupportTicketHistory
      :messages="current.messages"
      :attachments="current.attachments"
      :events="current.events"
      :is-staff="props.ctx.staff"
      :busy="busy"
      :loading="loading"
      :preview="preview"
      :preview-loading-id="previewLoadingId"
      @download="download"
      @preview="openPreview"
      @close-preview="closePreview"
    />
  </div>
</template>
