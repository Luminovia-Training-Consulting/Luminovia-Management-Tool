<script setup lang="ts">
import { useRuntimeConfig } from '#imports'
import { Send, Trash2 } from 'lucide-vue-next'
import { ref, shallowRef, onScopeDispose } from 'vue'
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
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'

interface QueuedAttachment {
  id: string
  key: string
  file: File
  documentId?: string
  status: 'ready' | 'uploading' | 'done' | 'error'
}

const props = defineProps<{ ctx: Desk }>()
const emit = defineEmits<{ created: [id: string] }>()
const config = useRuntimeConfig().public
const draft = ref<Draft>({
  title: '',
  description: '',
  category: 'general',
  course_run_id: '',
  claim_id: '',
  organisation_id: '',
})
const queue = shallowRef<QueuedAttachment[]>([])
const createdId = ref('')
const keys = new Map<string, string>()
const attachKeys = new Map<string, string>()
const error = ref('')
const busy = ref(false)
const ctrl = new AbortController()
onScopeDispose(() => ctrl.abort())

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
    additions.push({ id: crypto.randomUUID(), key, file, status: 'ready' })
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
  const signal = AbortSignal.any([ctrl.signal, props.ctx.signal])
  busy.value = true
  error.value = ''
  try {
    let id = createdId.value
    if (!id) {
      const signature = JSON.stringify(draft.value)
      const key = keys.get(signature) ?? crypto.randomUUID()
      keys.set(signature, key)
      id = await createTicket({ ...props.ctx, signal }, draft.value, key)
      if (signal.aborted) return
      createdId.value = id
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
  <Card accent="pink" class="max-w-3xl rounded-2xl p-5">
    <form class="grid min-w-0 gap-4" @submit.prevent="submit">
      <label class="grid gap-1 text-sm font-medium"
        >Titel<Input v-model="draft.title" maxlength="200" required :disabled="busy || !!createdId"
      /></label>
      <label class="grid gap-1 text-sm font-medium"
        >Kategorie<Select v-model="draft.category" :disabled="busy || !!createdId"
          ><option v-for="(label, key) in categories" :key="key" :value="key">{{ label }}</option></Select
        ></label
      >
      <label class="grid gap-1 text-sm font-medium"
        >Beschreibung<Textarea
          v-model="draft.description"
          rows="7"
          maxlength="12000"
          required
          :disabled="busy || !!createdId"
      /></label>
      <div class="grid gap-2">
        <span class="text-sm font-medium">Anhänge (optional)</span>
        <FilePicker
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
            <span class="min-w-0 flex-1 truncate wrap-anywhere">{{ item.file.name }}</span>
            <div class="flex items-center gap-2">
              <span v-if="item.status === 'uploading'" class="text-xs text-muted-foreground"
                >Wird hochgeladen …</span
              >
              <span v-else-if="item.status === 'done'" class="text-xs text-success">Angehängt</span>
              <span v-else-if="item.status === 'error'" class="text-xs text-danger">Fehlgeschlagen</span>
              <Button
                v-if="item.status !== 'done'"
                type="button"
                variant="ghost"
                size="icon"
                :aria-label="`${item.file.name} entfernen`"
                :disabled="busy"
                @click="removeFile(item.id)"
              >
                <Trash2 class="size-4" aria-hidden="true" />
              </Button>
            </div>
          </li>
        </ul>
        <p class="text-sm text-muted-foreground">
          Keine Passwörter oder Zugangsschlüssel eintragen. Ausgewählte Dateien werden nach der Erstellung
          unter deinen persönlichen Materialien gespeichert und direkt angehängt.
        </p>
      </div>
      <template v-for="[key, source, label] in relations" :key="key">
        <label v-if="ctx.context[source].length" class="grid gap-1 text-sm font-medium"
          >{{ label }} (optional)<Select v-model="draft[key]" :disabled="busy || !!createdId"
            ><option value="">Keine Verknüpfung</option>
            <option v-for="row in ctx.context[source]" :key="row.id" :value="row.id">
              {{ row.label }}
            </option></Select
          ></label
        >
      </template>
      <Alert v-if="error" tone="destructive">{{ error }}</Alert>
      <div class="flex flex-wrap gap-2">
        <Button
          type="submit"
          variant="brand"
          shape="pill"
          :disabled="busy || (!createdId && (!draft.title.trim() || !draft.description.trim()))"
          ><Send aria-hidden="true" />{{
            createdId ? 'Anhänge erneut hochladen' : 'Ticket erstellen'
          }}</Button
        >
        <Button
          v-if="createdId"
          type="button"
          variant="outline"
          shape="pill"
          @click="emit('created', createdId)"
          >Ticket öffnen</Button
        >
      </div>
    </form>
  </Card>
</template>
