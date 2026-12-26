<script setup lang="ts">
import { computed, defineAsyncComponent, ref, shallowRef, watch } from 'vue'
import CourseResourceList from '~/components/organisms/CourseResourceList.vue'
import CourseMaterialShareForm from '~/components/organisms/CourseMaterialShareForm.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { portalCardClass, toneAt } from '~/lib/tones'
import { courseFailure } from '~/lib/course-library'
import { expandMaterialZipFiles, uploadFailure } from '~/lib/document-upload'
import {
  changeMaterial,
  mayShare,
  reviewedVersions,
  shareMaterial,
  uploadMaterial,
  type Audience,
  type CourseWorkspace,
  type ReviewedVersion,
  type WorkspaceContext,
} from '~/lib/course-workspace'
import { safeRandomUuid } from '~/lib/random-uuid'

const CourseScormMaterials = defineAsyncComponent(() => import('./CourseScormMaterials.vue'))
const CourseH5pPlayback = defineAsyncComponent(() => import('./CourseH5pPlayback.vue'))

const props = defineProps<{
  ctx?: WorkspaceContext
  workspace: CourseWorkspace
  company: boolean
}>()

const busy = defineModel<boolean>('busy', { required: true })
const error = defineModel<string>('error', { required: true })
const notice = defineModel<string>('notice', { required: true })

const emit = defineEmits<{
  download: [id: string]
  refresh: []
  reload: []
}>()

const removing = ref('')
const audience = ref<Audience>('staff')
const category = ref<'material' | 'report'>('material')
const upload = shallowRef<{ file: File; key: string; version?: string }>()
const uploads = shallowRef<{ file: File; key: string; version?: string }[]>()
const reviewed = shallowRef<ReviewedVersion[]>()
const chosen = ref('')

const groups = computed(() => {
  const rows = props.workspace.resources ?? []
  return [
    {
      title: 'Lehrmaterial',
      items: rows.filter(
        (r) => r.category === 'material' && (r.audience === 'staff' || r.audience === 'client'),
      ),
    },
    {
      title: 'Lernmaterial',
      items: rows.filter(
        (r) => r.category === 'material' && (r.audience === 'participants' || r.audience === 'all'),
      ),
    },
    { title: 'Berichte', items: rows.filter((r) => r.category === 'report') },
  ].filter((group) => group.items.length)
})

const showPackages = computed(() => props.workspace.access.staff || props.workspace.access.learner)

watch(
  () => props.workspace,
  () => {
    upload.value = undefined
    uploads.value = undefined
    reviewed.value = undefined
    chosen.value = ''
    removing.value = ''
    category.value = 'material'
    audience.value = 'staff'
  },
)

function select(file: File) {
  void selectMany([file])
}

async function selectMany(files: File[]) {
  if (busy.value || !files.length) return
  error.value = ''
  const { files: expanded, skipped } = await expandMaterialZipFiles(files, props.ctx?.signal)
  if (skipped.length) {
    error.value = `Übersprungene ZIP-Einträge: ${skipped.slice(0, 5).join(', ')}${skipped.length > 5 ? ' …' : ''}`
  }
  const items = expanded.map((file) => ({ file, key: safeRandomUuid() }))
  upload.value = items[0]
  uploads.value = items.length > 1 ? items : undefined
}

async function switchSource() {
  const scope = props.ctx
  if (!scope || busy.value) return
  error.value = notice.value = chosen.value = ''
  if (reviewed.value) {
    reviewed.value = undefined
    return
  }
  busy.value = true
  try {
    const options = await reviewedVersions(scope, props.workspace)
    if (!scope.signal.aborted) reviewed.value = options
  } catch {
    if (!scope.signal.aborted) error.value = 'Geprüfte Dateiversionen konnten nicht geladen werden.'
  } finally {
    if (!scope.signal.aborted) busy.value = false
  }
}

async function execute(action: 'resource_remove' | 'resource_acknowledge' | 'share', id = '') {
  const scope = props.ctx
  if (!scope || busy.value || (action === 'resource_remove' && removing.value !== id)) return
  busy.value = true
  error.value = notice.value = ''
  let uploading = false
  try {
    if (action === 'share') {
      if (!props.company) return
      const queue = uploads.value?.length ? uploads.value : upload.value ? [upload.value] : []
      if (reviewed.value) {
        const version = reviewed.value.find((row) => row.id === chosen.value)?.id
        if (!version) return
        await shareMaterial(scope, props.workspace, version, audience.value, category.value)
        scope.signal.throwIfAborted()
        notice.value = 'Datei freigegeben.'
      } else {
        if (!queue.length) return
        let sharedCount = 0
        for (let i = 0; i < queue.length; i++) {
          const item = queue[i]!
          let version = item.version
          if (!version) {
            uploading = true
            version = await uploadMaterial(scope, props.workspace, item.file, item.key)
            scope.signal.throwIfAborted()
            item.version = version
            uploading = false
          }
          await shareMaterial(scope, props.workspace, version, audience.value, category.value)
          scope.signal.throwIfAborted()
          sharedCount++
        }
        notice.value = sharedCount > 1 ? `${sharedCount} Dateien freigegeben.` : 'Datei freigegeben.'
      }
    } else {
      await changeMaterial(scope, props.workspace, id, action)
      scope.signal.throwIfAborted()
      notice.value = action === 'resource_remove' ? 'Freigabe aufgehoben.' : 'Als gelesen markiert.'
    }
    if (!scope.signal.aborted) emit('reload')
  } catch (err) {
    if (scope.signal.aborted) return
    error.value = uploading
      ? uploadFailure(err)
      : courseFailure(err) === 'denied'
        ? 'Keine Berechtigung für diese Aktion.'
        : action === 'share'
          ? 'Die Freigabe wurde nicht bestätigt. Bitte prüfe die Dateiliste.'
          : 'Änderung nicht bestätigt. Bitte die Liste aktualisieren.'
  } finally {
    if (!scope.signal.aborted) busy.value = false
  }
}
</script>

<template>
  <UAlert
    v-if="!workspace.lms && !workspace.academy"
    color="info"
    variant="subtle"
    description="Das LMS ist für diesen Kurs deaktiviert. Hier siehst du die für dich freigegebenen Kursmaterialien."
  />
  <UAlert v-if="busy" color="info" variant="subtle" role="status" description="Anfrage wird verarbeitet …" />
  <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
  <AsyncState v-if="!groups.length" state="empty" message="Keine Kursmaterialien freigegeben." />
  <UCard
    v-for="(group, index) in groups"
    :key="group.title"
    :class="[portalCardClass({ accent: toneAt(index) }), 'min-w-0']"
  >
    <CourseResourceList
      v-bind="group"
      v-model:removing="removing"
      :busy="busy"
      :acknowledge="
        workspace.lms &&
        workspace.writable &&
        (workspace.academy || workspace.access.learner || mayShare(workspace))
      "
      :read-only="!workspace.writable || (workspace.academy && !mayShare(workspace))"
      @download="$emit('download', $event)"
      @ack="execute('resource_acknowledge', $event)"
      @remove="execute('resource_remove', $event)"
    />
  </UCard>
  <UAlert
    v-if="mayShare(workspace) && !company"
    color="info"
    variant="subtle"
    description="Für Materialfreigaben muss der Durchführung eine Firma zugeordnet sein."
  />
  <UCard v-if="mayShare(workspace) && company" :class="[portalCardClass({ accent: 'mint' }), 'min-w-0']">
    <CourseMaterialShareForm
      v-model:chosen="chosen"
      v-model:audience="audience"
      v-model:category="category"
      :workspace="workspace"
      :busy="busy"
      :reviewed="reviewed"
      :upload="upload"
      :uploads="uploads"
      @switch-source="switchSource"
      @select="select"
      @files="selectMany"
      @submit="execute('share')"
    />
  </UCard>
  <template v-if="showPackages">
    <CourseScormMaterials
      :key="`${workspace.id}:scorm`"
      :ctx="ctx"
      :run-id="workspace.id"
      :editable="workspace.lms && workspace.access.staff && workspace.writable"
      :allow-runtime="workspace.lms"
      :existing-only="!workspace.lms"
    />
    <CourseH5pPlayback
      :key="`${workspace.id}:h5p`"
      :ctx="ctx"
      :run-id="workspace.id"
      :allow-assessment="workspace.lms"
      :existing-only="!workspace.lms"
    />
  </template>
  <UButton
    color="primary"
    variant="soft"
    icon="i-lucide-refresh-cw"
    class="justify-self-start rounded-full"
    :disabled="busy"
    @click="$emit('refresh')"
  >
    Materialien aktualisieren
  </UButton>
</template>
