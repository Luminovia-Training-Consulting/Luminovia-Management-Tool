<script setup lang="ts">
import { useRuntimeConfig } from '#imports'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import {
  createTicket,
  ticket,
  ticketDraft,
  updateTicket,
  categories,
  relations,
  supportFailure,
  type Draft,
  type Desk,
} from '~/lib/support'
import { acceptedFiles, uploadDocument } from '~/lib/document-upload'
import { abortSignalAny } from '~/lib/abort-signal'
import { formatBytesDe } from '~/lib/format-cache'
import { invalidateDomainQueries, registerPortalCacheClearHook } from '~/lib/query-client'
import { safeRandomUuid } from '~/lib/random-uuid'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'

interface QueuedAttachment {
  id: string
  key: string
  file: File
  documentId?: string
  status: 'ready' | 'uploading' | 'done' | 'error'
}

const DRAFT_KEY_PREFIX = 'luminovia.support-draft:'
const DRAFT_PERSIST_DELAY_MS = 300

function emptyDraft(): Draft {
  return {
    title: '',
    description: '',
    category: 'general',
    course_run_id: '',
    claim_id: '',
    organisation_id: '',
  }
}

function isEmptyDraft(value: Draft): boolean {
  return (
    !value.title &&
    !value.description &&
    value.category === 'general' &&
    !value.course_run_id &&
    !value.claim_id &&
    !value.organisation_id
  )
}

function clearAllStoredDrafts() {
  if (typeof window === 'undefined') return
  try {
    const keysToRemove: string[] = []
    for (let i = 0; i < window.sessionStorage.length; i += 1) {
      const key = window.sessionStorage.key(i)
      if (key && key.startsWith(DRAFT_KEY_PREFIX)) keysToRemove.push(key)
    }
    for (const key of keysToRemove) window.sessionStorage.removeItem(key)
  } catch {
    /* Storage may be unavailable in restricted contexts. */
  }
}

const props = defineProps<{ ctx: Desk }>()
const emit = defineEmits<{ created: [id: string] }>()
const config = useRuntimeConfig().public
const draft = ref<Draft>(emptyDraft())
const recoveredDraft = ref(false)
const queue = shallowRef<QueuedAttachment[]>([])
const createdId = ref('')
const keys = new Map<string, string>()
const attachKeys = new Map<string, string>()
const error = ref('')
const busy = ref(false)
const ctrl = new AbortController()
let restoring = false
let draftPersistTimer: ReturnType<typeof setTimeout> | undefined
let pendingPersist: { key: string; value: Draft } | undefined

function cancelDraftPersist() {
  if (draftPersistTimer !== undefined) {
    clearTimeout(draftPersistTimer)
    draftPersistTimer = undefined
  }
  pendingPersist = undefined
}

function persistDraftNow(key: string, value: Draft) {
  if (typeof window === 'undefined') return
  try {
    if (isEmptyDraft(value)) window.sessionStorage.removeItem(key)
    else window.sessionStorage.setItem(key, JSON.stringify(value))
  } catch {
    /* Storage may be unavailable or full in restricted contexts. */
  }
}

function flushDraftPersist() {
  if (!pendingPersist) return
  const { key, value } = pendingPersist
  cancelDraftPersist()
  if (!restoring && !createdId.value) persistDraftNow(key, value)
}

const unregisterClear = registerPortalCacheClearHook(() => {
  cancelDraftPersist()
  clearAllStoredDrafts()
  restoring = true
  draft.value = emptyDraft()
  queue.value = []
  recoveredDraft.value = false
  error.value = ''
  createdId.value = ''
  restoring = false
})
onScopeDispose(() => {
  flushDraftPersist()
  ctrl.abort()
  unregisterClear()
})

const storageKey = computed(() => `${DRAFT_KEY_PREFIX}${props.ctx.session.user.id}`)
const totalQueueBytes = computed(() => queue.value.reduce((sum, item) => sum + item.file.size, 0))
const hasDraftContent = computed(() => !isEmptyDraft(draft.value) || queue.value.length > 0)
const categoryItems = Object.entries(categories).map(([value, label]) => selectItem(label, value))
function relationItems(source: 'courses' | 'claims' | 'organisations') {
  return [
    selectItem('Keine Verknüpfung', ''),
    ...props.ctx.context[source].map((row) => selectItem(row.label, row.id)),
  ]
}

function readStoredDraft(key: string): Draft | null {
  if (typeof window === 'undefined') return null
  try {
    const raw = window.sessionStorage.getItem(key)
    if (!raw) return null
    const parsed: unknown = JSON.parse(raw)
    if (!parsed || typeof parsed !== 'object') return null
    const rec = parsed as Record<string, unknown>
    const category =
      typeof rec.category === 'string' && Object.hasOwn(categories, rec.category)
        ? (rec.category as Draft['category'])
        : 'general'
    const validRel = (
      field: 'course_run_id' | 'claim_id' | 'organisation_id',
      source: 'courses' | 'claims' | 'organisations',
    ) => {
      const value = typeof rec[field] === 'string' ? rec[field] : ''
      return value && props.ctx.context[source].some((entry) => entry.id === value) ? value : ''
    }
    const next: Draft = {
      title: typeof rec.title === 'string' ? rec.title.slice(0, 200) : '',
      description: typeof rec.description === 'string' ? rec.description.slice(0, 12000) : '',
      category,
      course_run_id: validRel('course_run_id', 'courses'),
      claim_id: validRel('claim_id', 'claims'),
      organisation_id: validRel('organisation_id', 'organisations'),
    }
    return isEmptyDraft(next) ? null : next
  } catch {
    return null
  }
}

function clearStoredDraft(key: string) {
  if (typeof window === 'undefined') return
  try {
    window.sessionStorage.removeItem(key)
  } catch {
    /* Storage may be unavailable in restricted contexts. */
  }
}

function discardDraft() {
  if (busy.value || createdId.value) return
  cancelDraftPersist()
  draft.value = emptyDraft()
  queue.value = []
  recoveredDraft.value = false
  error.value = ''
  clearStoredDraft(storageKey.value)
}

watch(
  storageKey,
  (key) => {
    cancelDraftPersist()
    restoring = true
    const stored = readStoredDraft(key)
    draft.value = stored ?? emptyDraft()
    recoveredDraft.value = !!stored
    restoring = false
  },
  { immediate: true },
)

watch(
  draft,
  (value) => {
    if (restoring || createdId.value || typeof window === 'undefined') return
    const key = storageKey.value
    const snapshot: Draft = { ...value }
    cancelDraftPersist()
    pendingPersist = { key, value: snapshot }
    draftPersistTimer = setTimeout(() => {
      draftPersistTimer = undefined
      pendingPersist = undefined
      if (restoring || createdId.value) return
      persistDraftNow(key, snapshot)
    }, DRAFT_PERSIST_DELAY_MS)
  },
  { deep: true },
)

function fileKey(file: File) {
  return `${file.name}:${file.size}:${file.lastModified}`
}
function addFiles(files: File[]) {
  const existing = new Set(queue.value.map((item) => item.key))
  const additions: QueuedAttachment[] = []
  for (const file of files) {
    const key = fileKey(file)
    if (existing.has(key)) continue
    existing.add(key)
    additions.push({ id: safeRandomUuid(), key, file, status: 'ready' })
  }
  if (additions.length) queue.value = [...queue.value, ...additions]
}
function removeFile(id: string) {
  if (busy.value) return
  queue.value = queue.value.filter((item) => item.id !== id)
}
function updateItem(id: string, patch: Partial<QueuedAttachment>) {
  queue.value = queue.value.map((item) => (item.id === id ? { ...item, ...patch } : item))
}

async function uploadPending(id: string, signal: AbortSignal) {
  let failed = 0
  for (const entry of queue.value) {
    if (entry.status === 'done') continue
    updateItem(entry.id, { status: 'uploading' })
    try {
      let documentId = entry.documentId
      if (!documentId) {
        const uploaded = await uploadDocument(
          props.ctx.client,
          props.ctx.session,
          config,
          { scope: 'personal', kind: 'material' },
          entry.file,
          entry.id,
          signal,
        )
        documentId = uploaded.id
        updateItem(entry.id, { documentId })
      }
      const fresh = await ticket({ ...props.ctx, signal }, id)
      await updateTicket(
        { ...props.ctx, signal },
        fresh,
        'attach',
        ticketDraft(fresh),
        attachKeys,
        documentId,
      )
      updateItem(entry.id, { status: 'done' })
    } catch {
      if (signal.aborted) return false
      failed++
      updateItem(entry.id, { status: 'error' })
    }
  }
  return failed === 0
}

async function submit() {
  if (busy.value) return
  const signal = abortSignalAny([ctrl.signal, props.ctx.signal])
  busy.value = true
  error.value = ''
  try {
    let id = createdId.value
    if (!id) {
      const signature = JSON.stringify(draft.value)
      const key = keys.get(signature) ?? safeRandomUuid()
      keys.set(signature, key)
      id = await createTicket({ ...props.ctx, signal }, draft.value, key)
      if (signal.aborted) return
      invalidateDomainQueries('support:')
      createdId.value = id
      recoveredDraft.value = false
      cancelDraftPersist()
      clearStoredDraft(storageKey.value)
    }
    if (!queue.value.length || (await uploadPending(id, signal))) {
      if (!signal.aborted) emit('created', id)
    } else if (!signal.aborted) {
      error.value =
        'Ticket wurde erstellt, aber mindestens ein Anhang konnte nicht hochgeladen werden. Du kannst es erneut versuchen oder das Ticket direkt öffnen.'
    }
  } catch (cause) {
    if (!signal.aborted) error.value = supportFailure(cause)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <UCard :class="['max-w-3xl', portalCardClass({ accent: 'pink' })]" :ui="{ body: 'p-4 sm:p-5' }">
    <form class="grid min-w-0 gap-4" @submit.prevent="submit">
      <UAlert
        v-if="recoveredDraft && !createdId"
        color="info"
        variant="subtle"
        role="status"
        title="Dein gespeicherter Entwurf wurde wiederhergestellt."
      />
      <label class="grid gap-1 text-sm font-medium"
        >Titel<UInput
          :model-value="draft.title"
          maxlength="200"
          required
          :disabled="busy || !!createdId"
          class="w-full"
          @update:model-value="draft.title = String($event ?? '')"
      /></label>
      <label class="grid gap-1 text-sm font-medium"
        >Kategorie<USelect
          :model-value="draft.category"
          :items="categoryItems"
          value-key="value"
          label-key="label"
          :disabled="busy || !!createdId"
          class="w-full"
          @update:model-value="draft.category = String($event ?? 'general') as Draft['category']"
      /></label>
      <label class="grid gap-1 text-sm font-medium">
        <span class="flex flex-wrap items-center justify-between gap-2">
          <span>Beschreibung</span>
          <span class="text-xs font-normal text-muted tabular-nums">
            {{ draft.description.length }} / 12000
          </span>
        </span>
        <UTextarea
          :model-value="draft.description"
          :rows="7"
          maxlength="12000"
          required
          :disabled="busy || !!createdId"
          class="w-full"
          @update:model-value="draft.description = String($event ?? '')"
        />
      </label>
      <div class="grid gap-2">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="text-sm font-medium">Anhänge (optional)</span>
          <span v-if="queue.length" class="text-xs text-muted tabular-nums">
            {{ queue.length }} Datei{{ queue.length === 1 ? '' : 'en' }} ·
            {{ formatBytesDe(totalQueueBytes) }}
          </span>
        </div>
        <PortalFilePicker
          label="Anhänge auswählen"
          :accept="acceptedFiles"
          multiple
          :disabled="busy"
          @files="addFiles"
        />
        <ul v-if="queue.length" class="divide-y divide-hairline rounded-xl border border-hairline px-3">
          <li
            v-for="item in queue"
            :key="item.id"
            class="flex flex-wrap items-center justify-between gap-2 py-2 text-sm"
          >
            <div class="flex min-w-0 flex-1 items-baseline gap-2">
              <span class="min-w-0 truncate wrap-anywhere">{{ item.file.name }}</span>
              <span class="shrink-0 text-xs text-muted tabular-nums">{{
                formatBytesDe(item.file.size)
              }}</span>
            </div>
            <div class="flex items-center gap-2">
              <span v-if="item.status === 'uploading'" class="text-xs text-muted">Wird hochgeladen …</span>
              <span v-else-if="item.status === 'done'" class="text-xs text-success">Angehängt</span>
              <span v-else-if="item.status === 'error'" class="text-xs text-danger">Fehlgeschlagen</span>
              <UButton
                v-if="item.status !== 'done'"
                type="button"
                color="neutral"
                variant="ghost"
                square
                icon="i-lucide-trash-2"
                :aria-label="`${item.file.name} entfernen`"
                :disabled="busy"
                @click="removeFile(item.id)"
              />
            </div>
          </li>
        </ul>
        <p class="text-sm text-muted">
          Keine Passwörter oder Zugangsschlüssel eintragen. Ausgewählte Dateien werden nach der Erstellung
          unter deinen persönlichen Materialien gespeichert und direkt angehängt.
        </p>
      </div>
      <template v-for="[key, source, label] in relations" :key="key">
        <label v-if="ctx.context[source].length" class="grid gap-1 text-sm font-medium"
          >{{ label }} (optional)<USelect
            :model-value="toSelectValue(draft[key])"
            :items="relationItems(source)"
            value-key="value"
            label-key="label"
            :disabled="busy || !!createdId"
            class="w-full"
            @update:model-value="draft[key] = fromSelectValue($event)"
        /></label>
      </template>
      <UAlert v-if="error" color="error" variant="subtle" role="alert" :title="error" />
      <div class="flex flex-wrap gap-2">
        <UButton
          type="submit"
          color="primary"
          variant="solid"
          icon="i-lucide-send"
          class="rounded-full btn-brand-gradient text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
          :disabled="busy || (!createdId && (!draft.title.trim() || !draft.description.trim()))"
          >{{ createdId ? 'Anhänge erneut hochladen' : 'Ticket erstellen' }}</UButton
        >
        <UButton
          v-if="hasDraftContent && !createdId"
          type="button"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :disabled="busy"
          @click="discardDraft"
          >Entwurf verwerfen</UButton
        >
        <UButton
          v-if="createdId"
          type="button"
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="emit('created', createdId)"
          >Ticket öffnen</UButton
        >
      </div>
    </form>
  </UCard>
</template>
