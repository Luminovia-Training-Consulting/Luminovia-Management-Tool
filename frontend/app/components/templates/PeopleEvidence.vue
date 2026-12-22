<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { computed, ref, shallowRef, watch } from 'vue'
import { Download } from 'lucide-vue-next'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ProfileFileList from '~/components/molecules/ProfileFileList.vue'
import ProfileUpload from '~/components/molecules/ProfileUpload.vue'
import PeopleQualifications from '~/components/templates/PeopleQualifications.vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import type { Person } from '~/lib/people-directory'
import type { ProfileFile } from '~/lib/profile'
import {
  personDetails,
  delegatedTarget,
  certificateAllowed,
  managedFiles,
  delegatedUpload,
  type PeopleContext,
  type PersonDetails,
} from '~/lib/people-details'
import { downloadDocument } from '~/lib/document-download'
import { uploadFailure } from '~/lib/document-upload'
import { companyFailure } from '~/lib/company-directory'

const props = defineProps<{ ctx: PeopleContext; person: Person; hideHeading?: boolean }>()
const emit = defineEmits<{ loaded: [details: PersonDetails] }>()
const config = useRuntimeConfig().public
type Kind = ProfileFile['kind']
const labels = { cv: 'Lebenslauf', certificate: 'Zertifikate' }
const kinds = computed<Kind[]>(() =>
  certificateAllowed(props.ctx, props.person) ? ['cv', 'certificate'] : ['cv'],
)
const details = shallowRef<PersonDetails>()
const failure = ref<'unavailable' | 'denied'>()
const files = ref<Partial<Record<Kind, ProfileFile[]>>>({})
const failed = ref({ cv: false, certificate: false })
const editable = ref(false)
const retry = ref(0)
const sending = ref('')
const downloading = ref('')
const downloadError = ref('')
const errors = ref({ cv: '', certificate: '' })
const notices = ref({ cv: '', certificate: '' })
let context: PeopleContext | undefined
async function refresh(kind: Kind) {
  const ctx = context
  if (!ctx || ctx.signal.aborted) return
  delete files.value[kind]
  failed.value[kind] = false
  try {
    const rows = await managedFiles(ctx, props.person, kind)
    if (!ctx.signal.aborted) files.value[kind] = rows
  } catch {
    if (!ctx.signal.aborted) failed.value[kind] = true
  }
}
watch(
  [() => props.ctx, () => props.person, retry],
  async (_, __, cleanup) => {
    const ctrl = new AbortController()
    cleanup(() => ctrl.abort())
    const signal = AbortSignal.any([props.ctx.signal, ctrl.signal])
    const ctx = { ...props.ctx, signal }
    context = ctx
    details.value = undefined
    editable.value = false
    failure.value = undefined
    files.value = {}
    sending.value = downloading.value = downloadError.value = ''
    errors.value = { cv: '', certificate: '' }
    notices.value = { cv: '', certificate: '' }
    try {
      if (props.person.account) {
        await Promise.all([
          refresh('cv'),
          certificateAllowed(ctx, props.person) && refresh('certificate'),
          delegatedTarget(ctx, props.person).then((allowed) => {
            if (!signal.aborted) editable.value = allowed
          }),
        ])
      } else {
        const result = await personDetails(ctx, props.person.id)
        if (!signal.aborted) {
          details.value = result
          emit('loaded', result)
        }
      }
    } catch (error) {
      if (!signal.aborted) failure.value = companyFailure(error)
    }
  },
  { immediate: true },
)
function edit(kind: Kind) {
  errors.value[kind] = ''
  notices.value[kind] = ''
}
async function upload(kind: Kind, file: File, request: string) {
  const ctx = context
  if (!ctx || ctx.signal.aborted || !editable.value || sending.value) return
  sending.value = kind
  edit(kind)
  try {
    await delegatedUpload(ctx, props.person, kind, file, request, config)
    if (ctx.signal.aborted) return
    notices.value[kind] = file.name + ' wurde dem Konto zugeordnet.'
    await refresh(kind)
  } catch (error) {
    if (!ctx.signal.aborted) errors.value[kind] = uploadFailure(error)
  } finally {
    if (!ctx.signal.aborted) sending.value = ''
  }
}
async function download(file: { id: string; current_version_id: string | null }) {
  const ctx = context
  if (!ctx || ctx.signal.aborted || downloading.value || !file.current_version_id) return
  downloading.value = file.id
  downloadError.value = ''
  try {
    await downloadDocument({
      ...ctx,
      config,
      documentId: file.id,
      ownerId: props.person.id,
      expectedVersionId: file.current_version_id,
    })
  } catch {
    if (!ctx.signal.aborted) downloadError.value = file.id
  } finally {
    if (!ctx.signal.aborted) downloading.value = ''
  }
}
</script>
<template>
  <section
    class="grid min-w-0 gap-4 bg-muted/40 p-5 text-sm"
    :aria-label="'Details zu ' + (details?.display_name || person.display_name)"
  >
    <AsyncState v-if="failure" :state="failure" @retry="retry++" />
    <template v-if="person.account">
      <PeopleQualifications :ctx="ctx" :person="person" :editable="editable" />
      <p v-if="editable">
        Uploads werden dem persönlichen Konto von
        <strong class="wrap-anywhere">{{ person.display_name }}</strong> zugeordnet.
      </p>
      <div class="grid min-w-0 gap-5 lg:grid-cols-2">
        <section v-for="kind in kinds" :key="kind" class="grid min-w-0 content-start gap-3">
          <h4 class="font-semibold">{{ labels[kind] }}</h4>
          <ProfileUpload
            v-if="editable"
            :label="labels[kind]"
            :disabled="!!sending || !files[kind]"
            :busy="sending === kind"
            :error="errors[kind]"
            :notice="notices[kind]"
            @edit="edit(kind)"
            @submit="(file, request) => upload(kind, file, request)"
          />
          <ProfileFileList
            :files="files[kind]"
            :failed="failed[kind]"
            :downloading="downloading"
            :download-error="downloadError"
            @download="download"
            @retry="refresh(kind)"
          />
        </section>
      </div>
    </template>
    <template v-else-if="details">
      <h3 v-if="!hideHeading" class="wrap-anywhere font-semibold">
        {{ details.display_name || person.display_name }}
      </h3>
      <p v-if="details.bio_de || details.bio_en" class="whitespace-pre-wrap wrap-anywhere">
        {{ details.bio_de || details.bio_en }}
      </p>
      <p v-if="details.teaching_experience" class="whitespace-pre-wrap wrap-anywhere">
        {{ details.teaching_experience }}
      </p>
      <p v-if="details.teaching_minutes !== null">
        Unterrichtszeit {{ details.teaching_minutes.toLocaleString('de') }} Min.
      </p>
      <p v-if="details.languages.length" class="wrap-anywhere">
        Sprachen · {{ details.languages.join(', ') }}
      </p>
      <div v-if="details.topics.length" class="flex flex-wrap gap-2">
        <Badge
          v-for="topic in details.topics"
          :key="topic.id"
          :variant="topic.verified ? 'success' : 'outline'"
          class="whitespace-normal wrap-anywhere"
        >
          {{ topic.label_de || topic.label_en }}{{ topic.verified ? ' · bestätigt' : '' }}
        </Badge>
      </div>
      <Button
        v-if="details.cv"
        variant="outline"
        class="justify-self-start"
        :disabled="!!downloading"
        @click="download(details.cv)"
        ><Download aria-hidden="true" />Lebenslauf herunterladen</Button
      >
      <Alert v-if="downloadError" tone="destructive">
        Download fehlgeschlagen. Öffne das Profil erneut.
      </Alert>
    </template>
    <AsyncState v-else-if="!failure" state="loading" />
  </section>
</template>
