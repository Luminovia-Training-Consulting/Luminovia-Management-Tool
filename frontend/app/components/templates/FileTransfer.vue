<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, ref, shallowRef, watch, onScopeDispose } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import { acceptedFiles, uploadDocument, uploadFailure, type UploadTarget } from '~/lib/document-upload'
import type { RequestContext } from '~/lib/scoped-rpc'
import {
  attachmentJobs,
  currentFile,
  replacement,
  kinds,
  scopes,
  type FileJob,
  type JobCursor,
  type LibraryFile,
} from '~/lib/files'

const props = defineProps<{ ctx: RequestContext; teaching: boolean; item?: LibraryFile }>()
const emit = defineEmits<{ saved: [] }>()
const config = useRuntimeConfig().public
const kind = ref('material')
const scope = ref('personal')
const search = ref('')
const jobs = shallowRef<FileJob[]>([])
const cursor = shallowRef<JobCursor | null>(null)
const job = ref('')
const file = shallowRef<File>()
const error = ref('')
const busy = ref(false)
const pending = ref(false)
const retry = ref(0)
const ctrl = new AbortController()
onScopeDispose(() => ctrl.abort())
const ctx = { ...props.ctx, signal: AbortSignal.any([ctrl.signal, props.ctx.signal]) }
const target = computed<UploadTarget | undefined>(() => {
  if (props.item) return replacement(ctx, props.item, props.teaching)
  const selected = scope.value
  if (selected === 'job_before' || selected === 'job_after') {
    if (!ctx.permissions.includes('jobs.manage') || !jobs.value.some((entry) => entry.id === job.value))
      return
    return { scope: selected, kind: 'material', jobId: job.value }
  }
  const value = kind.value
  if (
    value === 'material' ||
    value === 'cv' ||
    value === 'certificate' ||
    value === 'contract' ||
    (value === 'invoice' && props.teaching)
  )
    return { scope: 'personal', kind: value }
  return undefined
})
const pdf = computed(() => target.value?.kind === 'contract' || target.value?.kind === 'invoice')
let key = ''
watch([scope, kind, job], () => {
  file.value = undefined
  error.value = ''
})
let lookup: AbortSignal
watch([scope, search, retry], (_, __, cleanup) => {
  jobs.value = []
  cursor.value = null
  job.value = ''
  if (scope.value === 'personal') return
  const request = new AbortController()
  lookup = AbortSignal.any([request.signal, ctx.signal])
  pending.value = true
  const timer = setTimeout(() => void loadJobs(), 240)
  cleanup(() => {
    clearTimeout(timer)
    request.abort()
    pending.value = false
  })
})
async function loadJobs() {
  const signal = lookup
  error.value = ''
  pending.value = true
  try {
    const result = await attachmentJobs({ ...ctx, signal }, search.value, cursor.value)
    if (signal.aborted) return
    jobs.value = [...jobs.value, ...result.items]
    cursor.value = result.next_cursor
  } catch {
    if (!signal.aborted) error.value = 'Aufträge konnten nicht geladen werden.'
  } finally {
    if (!signal.aborted) pending.value = false
  }
}
function select(value: File) {
  key = crypto.randomUUID()
  file.value = value
  error.value = ''
}
async function submit() {
  const chosen = file.value
  const dest = target.value
  if (busy.value || !dest || !chosen) return
  error.value = ''
  busy.value = true
  try {
    if (props.item) await currentFile(ctx, props.item)
    if ('jobId' in dest) await attachmentJobs(ctx, '', null, dest.jobId)
    await uploadDocument(ctx.client, ctx.session, config, dest, chosen, key, ctx.signal)
    if (!ctx.signal.aborted) emit('saved')
  } catch (cause) {
    if (!ctx.signal.aborted)
      error.value =
        cause instanceof Error && cause.message === 'changed'
          ? 'Die Auswahl hat sich geändert. Bitte neu laden.'
          : uploadFailure(cause)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <section class="grid min-w-0 gap-3 text-sm">
    <strong>{{ item ? 'Neue Version hochladen' : 'Datei hochladen' }}</strong>
    <template v-if="!item">
      <label v-if="ctx.permissions.includes('jobs.manage')"
        >Sichtbarkeit<Select v-model="scope" :disabled="busy"
          ><option v-for="id in ['personal', 'job_before', 'job_after'] as const" :key="id" :value="id">
            {{ scopes[id] }}
          </option></Select
        ></label
      >
      <label v-if="scope === 'personal'"
        >Kategorie<Select v-model="kind" :disabled="busy"
          ><option v-for="id in ['material', 'cv', 'certificate', 'contract'] as const" :key="id" :value="id">
            {{ kinds[id] }}
          </option>
          <option v-if="teaching" value="invoice">Rechnung</option></Select
        ></label
      >
      <template v-else>
        <SearchField
          v-model="search"
          label="Auftrag suchen"
          placeholder="Auftrag suchen"
          maxlength="120"
          :disabled="busy"
        />
        <label
          >Auftrag<Select v-model="job" :disabled="pending || busy"
            ><option value="">{{ pending ? 'Wird geladen …' : 'Auftrag auswählen' }}</option>
            <option v-for="entry in jobs" :key="entry.id" :value="entry.id">
              {{ entry.title }} · {{ entry.customer_name }} ·
              {{ entry.starts_at ? new Date(entry.starts_at).toLocaleString('de') : entry.id.slice(-8) }}
            </option></Select
          ></label
        >
        <Button v-if="cursor" variant="outline" :disabled="pending || busy" @click="loadJobs"
          >Weitere Aufträge</Button
        >
        <Button v-else-if="error && !jobs.length" variant="outline" @click="retry++">Erneut versuchen</Button>
      </template>
    </template>
    <FilePicker
      v-if="target"
      label="Datei auswählen"
      :accept="pdf ? '.pdf' : acceptedFiles"
      :disabled="busy"
      @select="select"
    />
    <p v-if="file" class="wrap-anywhere">{{ file.name }}</p>
    <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
    <Button :disabled="!file || busy || !target" class="justify-self-start" @click="submit">{{
      busy ? 'Wird geprüft …' : item ? 'Neue Version speichern' : 'Hochladen'
    }}</Button>
  </section>
</template>
