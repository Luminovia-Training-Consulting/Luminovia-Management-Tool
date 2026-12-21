<script setup lang="ts">
import { useRoute, useRouter, useRuntimeConfig } from '#app'
import { fileArchive } from '~/lib/file-batch'
import { saveBlob } from '~/lib/document-download'
import { ref, shallowRef, watch, computed } from 'vue'
import { FileText, Upload, ChevronRight, RefreshCw } from 'lucide-vue-next'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import Input from '~/components/ui/Input.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import FileTransfer from '~/components/templates/FileTransfer.vue'
import FileDetails from '~/components/templates/FileDetails.vue'
import FileArchive from '~/components/templates/FileArchive.vue'
import {
  discoverFiles,
  linkedFile,
  exactFile,
  kinds,
  scopes,
  statuses,
  fileSize,
  type LibraryFile,
} from '~/lib/files'
import type { RequestContext } from '~/lib/scoped-rpc'
import { readProfileRoles, type DocumentCursor } from '~/lib/profile'

const route = useRoute()
const router = useRouter()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const ctx = shallowRef<RequestContext>()
const filters = ref({
  search: typeof route.query.q === 'string' ? route.query.q.slice(0, 160) : '',
  kind: '',
  folder: '',
  tag: '',
  mine: false,
})
const rows = shallowRef<LibraryFile[]>([])
const selected = shallowRef<LibraryFile>()
const more = shallowRef<DocumentCursor>()
const error = ref<'denied' | 'unavailable'>()
const loading = ref(false)
const opening = ref(false)
const uploading = ref(false)
const message = ref('')
const issue = ref('')
const teaching = ref(false)
const revision = ref(0)
const config = useRuntimeConfig().public
const selection = ref(new Set<string>())
const selecting = ref(false)
const count = ref(0)
const batch = shallowRef<AbortController>()
function toggle(item: LibraryFile) {
  if (batch.value) return
  if (selection.value.has(item.id)) selection.value.delete(item.id)
  else if (item.status === 'clean' && item.current_version_id) selection.value.add(item.id)
}
function clearSelection() {
  batch.value?.abort()
  batch.value = undefined
  selecting.value = false
  selection.value.clear()
}
async function zip() {
  if (!ctx.value || batch.value || !selection.value.size) return
  const controller = new AbortController()
  batch.value = controller
  issue.value = message.value = ''
  count.value = 0
  const signal = AbortSignal.any([ctx.value.signal, controller.signal])
  try {
    const data = await fileArchive(
      { ...ctx.value, signal },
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
const archive = ref(false)
const anchor = computed(() =>
  /^#document=[a-f0-9-]{36}$/i.test(route.hash) ? route.hash.slice(1) : undefined,
)
const allowed = computed(
  () =>
    route.path === '/files' || permissions.value.some((p) => p === 'jobs.manage' || p === 'courses.manage'),
)
const open = computed({
  get: () => !!selected.value || uploading.value || opening.value,
  set: (value) => {
    if (!value) close()
  },
})
let request: AbortController | undefined
let detail: AbortController | undefined
function close() {
  detail?.abort()
  opening.value = uploading.value = false
  selected.value = undefined
  if (new URLSearchParams(route.hash.slice(1)).has('document'))
    void router.replace({ path: route.path, query: route.query, hash: '' })
}
async function inspect(item?: LibraryFile) {
  const active = ctx.value
  if (!active) return
  detail?.abort()
  detail = new AbortController()
  const signal = AbortSignal.any([detail.signal, active.signal])
  opening.value = true
  selected.value = undefined
  uploading.value = false
  issue.value = message.value = ''
  try {
    const id = item?.id ?? linkedFile(route.hash)
    if (!id) return
    const exact = await exactFile({ ...active, signal }, id)
    if (!signal.aborted) selected.value = item ? { ...item, ...exact } : exact
  } catch {
    if (!signal.aborted) issue.value = 'Datei nicht verfügbar oder kein Zugriff.'
  } finally {
    if (!signal.aborted) opening.value = false
  }
}
watch(
  [session, permissions, () => route.path],
  (_, previous, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = ctrl.signal
    selected.value = ctx.value = undefined
    issue.value = message.value = ''
    uploading.value = opening.value = teaching.value = false
    archive.value = false
    if (previous?.[0]?.user.id && previous[0].user.id !== session.value?.user.id)
      filters.value = { search: '', tag: '', folder: '', kind: '', mine: false }
    if (!session.value || !client || !allowed.value) return
    ctx.value = { client, session: session.value, permissions: permissions.value, signal }
    void readProfileRoles(client, session.value, signal)
      .then((roles) => {
        if (!signal.aborted)
          teaching.value = roles.some((role) => role === 'lecturer' || role === 'senior_lecturer')
      })
      .catch(() => {})
  },
  { immediate: true },
)
watch(
  [ctx, () => route.fullPath],
  () => {
    if (!ctx.value) return
    if (route.query.q !== undefined || route.query.document !== undefined) {
      const query = { ...route.query }
      const fragment = new URLSearchParams(route.hash.slice(1))
      if (!fragment.has('document') && query.document !== undefined) {
        try {
          fragment.set('document', linkedFile('', query.document) ?? '')
        } catch {
          fragment.set('document', '')
        }
      }
      delete query.document
      delete query.q
      void router.replace({ path: route.path, query, hash: fragment.size ? '#' + fragment.toString() : '' })
      return
    }
    if (new URLSearchParams(route.hash.slice(1)).has('document')) void inspect()
  },
  { immediate: true },
)
watch(
  [ctx, () => ({ ...filters.value }), revision],
  ([context], prev, cleanup) => {
    request?.abort()
    clearSelection()
    rows.value = []
    more.value = undefined
    error.value = undefined
    loading.value = !!context
    if (!context) return
    const timer = setTimeout(
      () => void load(),
      context === prev?.[0] && revision.value === prev?.[2] ? 250 : 0,
    )
    cleanup(() => {
      clearTimeout(timer)
      request?.abort()
    })
  },
  { immediate: true },
)
async function load() {
  const active = ctx.value
  if (!active) return
  request?.abort()
  request = new AbortController()
  const signal = AbortSignal.any([active.signal, request.signal])
  loading.value = true
  error.value = undefined
  try {
    const page = await discoverFiles({ ...active, signal }, filters.value, more.value)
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
function saved() {
  close()
  message.value = 'Änderung gespeichert.'
  revision.value++
}
function add() {
  close()
  message.value = issue.value = ''
  uploading.value = true
}
</script>
<template>
  <AsyncState v-if="!ctx" state="denied" />
  <div v-else :id="anchor" class="flex min-w-0 items-start gap-4">
    <section class="grid min-w-0 flex-1 gap-4">
      <header class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="text-lg font-semibold">Dateibibliothek</h2>
        <div class="flex gap-2">
          <Button
            size="icon"
            aria-label="Dateien aktualisieren"
            variant="outline"
            :disabled="loading"
            @click="revision++"
            ><RefreshCw aria-hidden="true"
          /></Button>
          <Button @click="add"><Upload aria-hidden="true" />Hochladen</Button>
        </div>
      </header>
      <Button
        class="justify-self-start"
        variant="outline"
        :aria-expanded="archive"
        @click="archive = !archive"
        >{{ archive ? 'Archiv schließen' : 'Archivierte Materialien' }}</Button
      >
      <FileArchive v-if="archive" :ctx="ctx" @restored="revision++" />
      <div class="grid min-w-0 gap-2 sm:grid-cols-2">
        <SearchField
          v-model="filters.search"
          label="Dateien suchen"
          placeholder="Dateien suchen"
          maxlength="160"
        />
        <Select v-model="filters.kind" aria-label="Kategorie"
          ><option value="">Alle Kategorien</option>
          <option v-for="(label, id) in kinds" :key="id" :value="id">{{ label }}</option></Select
        >
        <Input v-model="filters.folder" aria-label="Ordner" placeholder="Ordner" maxlength="80" />
        <Input v-model="filters.tag" aria-label="Tag" placeholder="Tag" maxlength="60" />
      </div>
      <div class="flex flex-wrap gap-2">
        <Button
          :variant="filters.mine ? 'secondary' : 'outline'"
          :aria-pressed="filters.mine"
          @click="filters.mine = !filters.mine"
          >Nur eigene Dateien</Button
        >
        <Button v-if="!selecting && rows.length" variant="outline" @click="selecting = true"
          >Mehrere auswählen</Button
        >
        <template v-if="selecting">
          <Button
            variant="outline"
            :disabled="!!batch"
            @click="
              selection = new Set(
                rows.filter((row) => row.status === 'clean' && row.current_version_id).map((row) => row.id),
              )
            "
            >Geladene auswählen</Button
          >
          <Button :disabled="!selection.size || !!batch" @click="zip">{{
            batch ? count + ' / ' + selection.size : 'ZIP laden (' + selection.size + ')'
          }}</Button>
          <Button variant="outline" @click="clearSelection">Abbrechen</Button>
        </template>
      </div>
      <p v-if="issue" role="alert" class="text-danger">{{ issue }}</p>
      <p v-if="message" role="status">{{ message }}</p>
      <Card v-if="rows.length" class="min-w-0 p-0"
        ><ul class="divide-y">
          <li v-for="row in rows" :key="row.id">
            <Button
              variant="ghost"
              class="h-auto w-full justify-start gap-3 p-4 text-left whitespace-normal"
              :aria-pressed="selecting ? selection.has(row.id) : selected?.id === row.id"
              :disabled="selecting && (!!batch || row.status !== 'clean' || !row.current_version_id)"
              @click="selecting ? toggle(row) : inspect(row)"
            >
              <Badge v-if="selecting && selection.has(row.id)">Ausgewählt</Badge>
              <FileText v-else class="shrink-0 text-muted-foreground" aria-hidden="true" />
              <span class="grid min-w-0 flex-1 gap-1">
                <strong class="wrap-anywhere">{{ row.original_name }}</strong>
                <span class="text-xs font-normal text-muted-foreground"
                  >{{ kinds[row.kind as keyof typeof kinds] ?? row.kind }} · {{ scopes[row.scope] }} ·
                  {{ fileSize(row.size_bytes) }}</span
                >
                <span
                  v-if="row.personal_folder || row.personal_tags?.length"
                  class="text-xs font-normal wrap-anywhere"
                  >{{ [row.personal_folder, ...(row.personal_tags ?? [])].filter(Boolean).join(' · ') }}</span
                >
              </span>
              <Badge v-if="row.status !== 'clean'" variant="secondary">{{
                statuses[row.status] ?? row.status
              }}</Badge>
              <ChevronRight class="shrink-0 text-muted-foreground" aria-hidden="true" />
            </Button>
          </li></ul
      ></Card>
      <AsyncState v-if="loading" state="loading" />
      <AsyncState v-else-if="error" :state="error" @retry="load" />
      <AsyncState v-else-if="!rows.length" state="empty" message="Keine passenden Dateien gefunden." />
      <Button v-else-if="more" variant="outline" @click="load">Weitere Dateien</Button>
    </section>
    <DetailInspector v-model:open="open" :title="uploading ? 'Upload' : 'Dateidetails'">
      <AsyncState v-if="opening" state="loading" />
      <FileDetails
        v-else-if="selected"
        :key="selected.id"
        :ctx="ctx"
        :item="selected"
        :teaching="teaching"
        @saved="saved"
      />
      <FileTransfer v-else-if="uploading" :ctx="ctx" :teaching="teaching" @saved="saved" />
    </DetailInspector>
  </div>
</template>
