<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import FileFiltersBar from '~/components/organisms/FileFiltersBar.vue'
import FileList from '~/components/organisms/FileList.vue'
import Button from '~/components/ui/Button.vue'
import { saveBlob } from '~/lib/document-download'
import { fileArchive } from '~/lib/file-batch'
import { discoverFiles, type LibraryFile } from '~/lib/files'
import type { DocumentCursor } from '~/lib/profile'
import type { RequestContext } from '~/lib/scoped-rpc'

const props = defineProps<{
  ctx: RequestContext
  selectedId?: string
  revision: number
  initialSearch: string
}>()

const issue = defineModel<string>('issue', { required: true })
const message = defineModel<string>('message', { required: true })
const loading = defineModel<boolean>('loading', { required: true })

defineEmits<{
  inspect: [item: LibraryFile]
}>()

const config = useRuntimeConfig().public
const filters = ref({
  search: props.initialSearch,
  kind: '',
  folder: '',
  tag: '',
  mine: false,
})
const rows = shallowRef<LibraryFile[]>([])
const more = shallowRef<DocumentCursor>()
const error = ref<'denied' | 'unavailable'>()
const selection = ref(new Set<string>())
const selecting = ref(false)
const count = ref(0)
const batch = shallowRef<AbortController>()
let request: AbortController | undefined

function toggle(item: LibraryFile) {
  if (batch.value) return
  if (selection.value.has(item.id)) selection.value.delete(item.id)
  else if (item.status === 'clean' && item.current_version_id) selection.value.add(item.id)
}
function selectAll() {
  selection.value = new Set(
    rows.value.filter((row) => row.status === 'clean' && row.current_version_id).map((row) => row.id),
  )
}
function clearSelection() {
  batch.value?.abort()
  batch.value = undefined
  selecting.value = false
  selection.value.clear()
}
async function zip() {
  if (batch.value || !selection.value.size) return
  const controller = new AbortController()
  batch.value = controller
  issue.value = message.value = ''
  count.value = 0
  const signal = AbortSignal.any([props.ctx.signal, controller.signal])
  try {
    const data = await fileArchive(
      { ...props.ctx, signal },
      config,
      rows.value.filter((item) => selection.value.has(item.id)),
      (value) => {
        if (!signal.aborted) count.value = value
      },
    )
    if (!signal.aborted) saveBlob(data, 'Dateien.zip')
  } catch {
    if (!signal.aborted)
      issue.value = 'Archiv nicht erstellt. Bitte prüfe die Dateiauswahl und die Zugriffsrechte.'
  } finally {
    if (batch.value === controller) batch.value = undefined
  }
}

async function load() {
  request?.abort()
  request = new AbortController()
  const signal = AbortSignal.any([props.ctx.signal, request.signal])
  loading.value = true
  error.value = undefined
  try {
    const page = await discoverFiles({ ...props.ctx, signal }, filters.value, more.value)
    if (signal.aborted) return
    const known = new Set(rows.value.map((row) => row.id))
    rows.value = [...rows.value, ...page.items.filter((item) => !known.has(item.id))]
    more.value = page.next_cursor ?? undefined
  } catch (cause) {
    if (!signal.aborted)
      error.value = (cause as { code?: string })?.code === '42501' ? 'denied' : 'unavailable'
  } finally {
    if (!signal.aborted) loading.value = false
  }
}

watch(
  () => props.ctx.session.user.id,
  (id, prev) => {
    if (prev && prev !== id) filters.value = { search: '', tag: '', folder: '', kind: '', mine: false }
  },
)

watch(
  [() => props.ctx, () => ({ ...filters.value }), () => props.revision],
  ([context], prev, cleanup) => {
    request?.abort()
    clearSelection()
    rows.value = []
    more.value = undefined
    error.value = undefined
    loading.value = true
    const timer = setTimeout(
      () => void load(),
      context === prev?.[0] && props.revision === prev?.[2] ? 250 : 0,
    )
    cleanup(() => {
      clearTimeout(timer)
      request?.abort()
    })
  },
  { immediate: true },
)
</script>

<template>
  <FileFiltersBar
    v-model:search="filters.search"
    v-model:kind="filters.kind"
    v-model:folder="filters.folder"
    v-model:tag="filters.tag"
    v-model:mine="filters.mine"
    :has-rows="!!rows.length"
    :selecting="selecting"
    :selected-count="selection.size"
    :batch-active="!!batch"
    :batch-count="count"
    @start-select="selecting = true"
    @select-all="selectAll"
    @zip="zip"
    @cancel-select="clearSelection"
  />
  <p v-if="issue" role="alert" class="text-danger">{{ issue }}</p>
  <p v-if="message" role="status">{{ message }}</p>
  <FileList
    v-if="rows.length"
    :rows="rows"
    :selecting="selecting"
    :selection="selection"
    :selected-id="selectedId"
    :batch-active="!!batch"
    @toggle="toggle"
    @inspect="$emit('inspect', $event)"
  />
  <AsyncState v-if="loading" state="loading" />
  <AsyncState v-else-if="error" :state="error" @retry="load" />
  <AsyncState v-else-if="!rows.length" state="empty" message="Keine passenden Dateien gefunden." />
  <Button v-else-if="more" variant="outline" @click="load">Weitere Dateien</Button>
</template>
