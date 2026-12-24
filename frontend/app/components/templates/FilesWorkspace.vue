<script setup lang="ts">
import { useRoute, useRouter } from '#app'
import { RefreshCw, Upload } from 'lucide-vue-next'
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import FileLibraryPanel from '~/components/templates/FileLibraryPanel.vue'
import Button from '~/components/ui/Button.vue'
import Tabs, { type TabItem } from '~/components/ui/Tabs.vue'
const FileArchive = defineAsyncComponent(() => import('~/components/templates/FileArchive.vue'))
const FileDetails = defineAsyncComponent(() => import('~/components/templates/FileDetails.vue'))
const FileTransfer = defineAsyncComponent(() => import('~/components/templates/FileTransfer.vue'))
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { exactFile, linkedFile, type LibraryFile } from '~/lib/files'
import { readProfileRoles } from '~/lib/profile'
import type { RequestContext } from '~/lib/scoped-rpc'

const ADMIN_FILES_PERMISSIONS = new Set([
  'jobs.manage',
  'courses.manage',
  'users.manage',
  'organisations.manage',
  'qualifications.verify',
  'taxonomy.manage',
  'contracts.manage',
  'finance.manage',
  'announcements.manage',
  'support.manage',
  'mail.settings.manage',
])

const route = useRoute()
const router = useRouter()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const ctx = shallowRef<RequestContext>()
const initialSearch = ref(typeof route.query.q === 'string' ? route.query.q.slice(0, 160) : '')
const searchRevision = ref(0)
const selected = shallowRef<LibraryFile>()
const loading = ref(false)
const opening = ref(false)
const uploading = ref(false)
const message = ref('')
const issue = ref('')
const teaching = ref(false)
const revision = ref(0)
const archiveRevision = ref(0)
const activeTab = ref('files')
const tabItems: readonly TabItem[] = [
  { value: 'files', label: 'Dateien' },
  { value: 'archive', label: 'Archiv' },
]
const anchor = computed(() =>
  /^#document=[a-f0-9-]{36}$/i.test(route.hash) ? route.hash.slice(1) : undefined,
)
const allowed = computed(
  () => route.path === '/files' || permissions.value.some((p) => ADMIN_FILES_PERMISSIONS.has(p)),
)
const open = computed({
  get: () => !!selected.value || uploading.value || opening.value,
  set: (value) => {
    if (!value) close()
  },
})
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
  [() => session.value?.user.id, permissions, () => route.path],
  (_, _previous, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = ctrl.signal
    selected.value = ctx.value = undefined
    issue.value = message.value = ''
    uploading.value = opening.value = teaching.value = false
    activeTab.value = 'files'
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
      if (typeof route.query.q === 'string') {
        initialSearch.value = route.query.q.slice(0, 160)
        searchRevision.value++
      }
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
function saved(kind?: 'archive' | 'delete' | 'update') {
  close()
  message.value = 'Änderung gespeichert.'
  revision.value++
  if (kind === 'archive' || kind === 'delete') archiveRevision.value++
}
function onFilesRemoved(ids: string[], archived: boolean) {
  if (selected.value && ids.includes(selected.value.id)) close()
  if (archived) archiveRevision.value++
}
function onFilesUpdated(
  patches: Array<{
    id: string
    personal_folder: string
    personal_tags: string[]
    personal_version: number
  }>,
) {
  if (!selected.value) return
  const patch = patches.find((entry) => entry.id === selected.value?.id)
  if (patch) selected.value = { ...selected.value, ...patch }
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
      <PageHeader
        accent="pink"
        :level="2"
        title="Dateibibliothek"
        description="Dateien, Kursmaterialien, Zertifikate und archivierte Dokumente verwalten."
      >
        <template #actions>
          <Button
            size="icon"
            shape="pill"
            aria-label="Dateien aktualisieren"
            variant="tinted"
            :disabled="loading"
            @click="activeTab === 'archive' ? archiveRevision++ : revision++"
            ><RefreshCw aria-hidden="true"
          /></Button>
          <Button shape="pill" @click="add"><Upload aria-hidden="true" />Hochladen</Button>
        </template>
      </PageHeader>
      <Tabs v-model="activeTab" :items="tabItems" label="Dateibereiche" content-class="pt-1">
        <template #files>
          <FileLibraryPanel
            v-model:issue="issue"
            v-model:message="message"
            v-model:loading="loading"
            :ctx="ctx"
            :selected-id="selected?.id"
            :revision="revision"
            :initial-search="initialSearch"
            :search-revision="searchRevision"
            :teaching="teaching"
            @inspect="inspect"
            @removed="onFilesRemoved"
            @updated="onFilesUpdated"
          />
        </template>
        <template #archive>
          <FileArchive :key="archiveRevision" :ctx="ctx" @restored="revision++" />
        </template>
      </Tabs>
    </section>
    <DetailInspector v-model:open="open" wide :title="uploading ? 'Upload' : 'Dateidetails'">
      <AsyncState v-if="opening" state="loading" />
      <FileDetails
        v-else-if="selected"
        :key="`${selected.id}-${selected.personal_version ?? 0}-${selected.current_version_id ?? ''}`"
        :ctx="ctx"
        :item="selected"
        :teaching="teaching"
        @saved="saved"
      />
      <FileTransfer v-else-if="uploading" :ctx="ctx" :teaching="teaching" @saved="saved('update')" />
    </DetailInspector>
  </div>
</template>
