<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { RefreshCw } from 'lucide-vue-next'
import CourseResourceList from '~/components/organisms/CourseResourceList.vue'
import CourseMaterialShareForm from '~/components/organisms/CourseMaterialShareForm.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import { toneAt } from '~/lib/tones'
import { courseFailure } from '~/lib/course-library'
import { uploadFailure } from '~/lib/document-upload'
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

watch(
  () => props.workspace,
  () => {
    upload.value = undefined
    reviewed.value = undefined
    chosen.value = ''
    removing.value = ''
    category.value = 'material'
    audience.value = 'staff'
  },
)

function select(file: File) {
  if (!busy.value) upload.value = { file, key: crypto.randomUUID() }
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
      const input = upload.value
      let version = reviewed.value
        ? reviewed.value.find((row) => row.id === chosen.value)?.id
        : input?.version
      if (!version) {
        if (!input || reviewed.value) return
        uploading = true
        version = await uploadMaterial(scope, props.workspace, input.file, input.key)
        scope.signal.throwIfAborted()
        upload.value = { ...input, version }
        uploading = false
      }
      await shareMaterial(scope, props.workspace, version, audience.value, category.value)
      scope.signal.throwIfAborted()
      notice.value = 'Datei freigegeben.'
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
  <Alert v-if="!workspace.lms && !workspace.academy" tone="info">
    Das LMS ist für diesen Kurs deaktiviert. Hier siehst du die für dich freigegebenen Kursmaterialien.
  </Alert>
  <Alert v-if="busy" tone="info">Anfrage wird verarbeitet …</Alert>
  <Alert v-if="error" tone="destructive">{{ error }}</Alert>
  <AsyncState v-if="!groups.length" state="empty" message="Keine Kursmaterialien freigegeben." />
  <Card
    v-for="(group, index) in groups"
    :key="group.title"
    :accent="toneAt(index)"
    class="min-w-0 rounded-2xl"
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
  </Card>
  <Alert v-if="mayShare(workspace) && !company" tone="info">
    Für Materialfreigaben muss der Durchführung eine Firma zugeordnet sein.
  </Alert>
  <Card v-if="mayShare(workspace) && company" accent="mint" class="min-w-0 rounded-2xl">
    <CourseMaterialShareForm
      v-model:chosen="chosen"
      v-model:audience="audience"
      v-model:category="category"
      :workspace="workspace"
      :busy="busy"
      :reviewed="reviewed"
      :upload="upload"
      @switch-source="switchSource"
      @select="select"
      @submit="execute('share')"
    />
  </Card>
  <Button variant="tinted" shape="pill" class="justify-self-start" :disabled="busy" @click="$emit('refresh')">
    <RefreshCw aria-hidden="true" />
    Materialien aktualisieren
  </Button>
</template>
