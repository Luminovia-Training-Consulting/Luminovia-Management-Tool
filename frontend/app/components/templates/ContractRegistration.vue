<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { ref, shallowRef, watch, computed, onScopeDispose } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ContractUpload from '~/components/molecules/ContractUpload.vue'
import {
  assertManager,
  eligibleLecturers,
  candidateDetail,
  registrationCandidates,
  registrationPayload,
  registerContract,
  type Contract,
  type ContractDraft,
  type Candidate,
  type Lecturer,
} from '~/lib/contracts'
import { downloadContract } from '~/lib/document-download'
import { uploadDocument, uploadFailure } from '~/lib/document-upload'
import type { CompanyContext } from '~/lib/company-directory'
const props = defineProps<{ ctx: CompanyContext; records: Contract[]; target?: string }>()
const emit = defineEmits<{ saved: []; close: [] }>()
const config = useRuntimeConfig().public
const controller = new AbortController()
const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
onScopeDispose(() => controller.abort())
const people = shallowRef<Lecturer[]>()
const files = shallowRef<Candidate[]>()
const lecturerSearch = ref('')
const selected = ref('')
const busy = ref(false)
const failed = ref(false)
const error = ref('')
const retry = ref(0)
const revision = ref(0)
const review = ref(false)
const draft = ref<ContractDraft>({ title: '', kind: 'master', parent: '', version: '', start: '', end: '' })
const keys = new Map<string, string>()
const filteredPeople = computed(() => {
  const all = people.value ?? []
  const term = lecturerSearch.value.trim().toLocaleLowerCase('de')
  if (!term) return all
  return all.filter(
    (person) => person.id === selected.value || person.display_name.toLocaleLowerCase('de').includes(term),
  )
})
const hasInvalidEndDate = computed(() => {
  if (!draft.value.start || !draft.value.end) return false
  const startMs = Date.parse(draft.value.start)
  const endMs = Date.parse(draft.value.end)
  if (!Number.isNaN(startMs) && !Number.isNaN(endMs)) return endMs <= startMs
  return draft.value.end <= draft.value.start
})
const parents = computed(() =>
  props.records.filter((row) => row.user_id === selected.value && row.document_version_id),
)
const peopleItems = computed(() =>
  filteredPeople.value.map((person) => ({ label: person.display_name, value: person.id })),
)
const fileItems = computed(() =>
  (files.value ?? []).map((file) => ({ label: file.file_name, value: file.version_id })),
)
const kindItems = [
  { label: 'Hauptvertrag', value: 'master' },
  { label: 'Nachtrag', value: 'addendum' },
]
const parentItems = computed(() =>
  parents.value.map((row) => ({ label: `${row.title} · Version ${row.version}`, value: row.id })),
)
function onSelectKind(value: unknown) {
  if (value === 'master' || value === 'addendum') draft.value.kind = value
}
watch(
  retry,
  async () => {
    failed.value = false
    try {
      const list = await eligibleLecturers(ctx)
      if (ctx.signal.aborted) return
      people.value = list
      if (props.target && list.some((item) => item.id === props.target)) selected.value = props.target
    } catch {
      if (!ctx.signal.aborted) failed.value = true
    }
  },
  { immediate: true },
)
watch(selected, async (user, _, cleanup) => {
  const ctrl = new AbortController()
  cleanup(() => ctrl.abort())
  const signal = AbortSignal.any([ctrl.signal, ctx.signal])
  draft.value = { title: '', kind: 'master', parent: '', version: '', start: '', end: '' }
  files.value = undefined
  error.value = ''
  if (!user) return
  try {
    const list = await registrationCandidates({ ...ctx, signal }, user)
    if (!signal.aborted) files.value = list
  } catch {
    if (!signal.aborted) error.value = 'Vertragsdateien konnten nicht geladen werden.'
  }
})
function selectFile(version: string | undefined) {
  draft.value.version = version ?? ''
  const file = files.value?.find((item) => item.version_id === version)
  if (file) draft.value.title = file.file_name.replace(/\.pdf$/i, '').slice(0, 200)
}
async function upload(file: File, request: string) {
  if (!selected.value || busy.value) return
  busy.value = true
  error.value = ''
  try {
    await assertManager(ctx)
    const receipt = await uploadDocument(
      ctx.client,
      ctx.session,
      config,
      { scope: 'personal', kind: 'contract', ownerId: selected.value },
      file,
      request,
      ctx.signal,
    )
    revision.value++
    files.value = await registrationCandidates(ctx, selected.value)
    if (!files.value.some((item) => item.version_id === receipt.current_version_id))
      throw new Error('contract_mismatch')
    selectFile(receipt.current_version_id)
  } catch (cause) {
    if (!ctx.signal.aborted) error.value = uploadFailure(cause)
  } finally {
    busy.value = false
  }
}
async function download() {
  if (busy.value || !draft.value.version) return
  busy.value = true
  error.value = ''
  try {
    const file = await candidateDetail(ctx, selected.value, draft.value.version)
    await downloadContract({
      ...ctx,
      config,
      userId: selected.value,
      versionId: file.version_id,
      name: file.file_name,
      sha256: file.sha256,
    })
  } catch {
    if (!ctx.signal.aborted) error.value = 'Der Beleg konnte nicht verifiziert werden.'
  } finally {
    busy.value = false
  }
}
async function save() {
  if (busy.value || !files.value || !people.value?.some((item) => item.id === selected.value)) return
  error.value = ''
  try {
    const input = draft.value
    const toUtc = (value: string) => {
      if (!value) return ''
      const parsed = new Date(value)
      return Number.isNaN(parsed.getTime()) ? '' : parsed.toISOString()
    }
    const payload = registrationPayload(
      selected.value,
      { ...input, start: toUtc(input.start), end: toUtc(input.end) },
      props.records,
      files.value,
    )
    if (!review.value) {
      review.value = true
      return
    }
    busy.value = true
    const key = JSON.stringify(payload)
    const request = keys.get(key) ?? crypto.randomUUID()
    keys.set(key, request)
    await registerContract(ctx, payload, request)
    if (!ctx.signal.aborted) emit('saved')
  } catch (cause) {
    if (!ctx.signal.aborted)
      error.value =
        cause instanceof Error && cause.message === 'dates'
          ? 'Das Enddatum muss nach dem Beginn liegen.'
          : 'Registrierung nicht bestätigt. Bitte prüfe die Vertragsdaten.'
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <form class="grid min-w-0 gap-4" @submit.prevent="save">
    <AsyncState v-if="failed" state="unavailable" @retry="retry++" />
    <AsyncState v-else-if="!people" state="loading" />
    <fieldset v-else class="grid min-w-0 gap-3 text-sm" :disabled="busy || review">
      <div class="grid min-w-0 gap-2">
        <SearchField
          v-if="people.length > 5"
          v-model="lecturerSearch"
          label="Lehrkraft suchen"
          placeholder="Name filtern …"
        />
        <label class="grid gap-1"
          >Lehrkraft<USelect
            :model-value="selected || undefined"
            :items="peopleItems"
            placeholder="Bitte auswählen"
            class="min-w-0 w-full"
            required
            @update:model-value="selected = typeof $event === 'string' ? $event : ''"
        /></label>
      </div>
      <template v-if="files">
        <ContractUpload :key="selected" :reset-key="revision" :busy="busy || review" @upload="upload" />
        <label class="grid gap-1"
          >Geprüftes PDF<USelect
            :model-value="draft.version || undefined"
            :items="fileItems"
            placeholder="Bitte auswählen"
            class="min-w-0 w-full"
            required
            @update:model-value="selectFile(typeof $event === 'string' ? $event : undefined)"
        /></label>
        <UButton
          v-if="draft.version"
          color="neutral"
          variant="outline"
          class="justify-self-start"
          @click="download"
          >PDF zur Prüfung laden</UButton
        >
        <label class="grid gap-1"
          >Titel<UInput v-model="draft.title" :maxlength="200" required class="w-full"
        /></label>
        <label class="grid gap-1"
          >Art<USelect
            :model-value="draft.kind"
            :items="kindItems"
            class="w-full"
            @update:model-value="onSelectKind"
        /></label>
        <label v-if="draft.kind === 'addendum'" class="grid gap-1"
          >Bezugsvertrag<USelect
            :model-value="draft.parent || undefined"
            :items="parentItems"
            placeholder="Bitte auswählen"
            class="w-full"
            required
            @update:model-value="draft.parent = typeof $event === 'string' ? $event : ''"
        /></label>
        <div class="grid gap-3 md:grid-cols-2">
          <label class="grid gap-1"
            >Beginn (lokale Zeit)<UInput v-model="draft.start" type="datetime-local" required class="w-full"
          /></label>
          <label class="grid gap-1"
            >Ende (lokale Zeit, optional)<UInput v-model="draft.end" type="datetime-local" class="w-full"
          /></label>
        </div>
        <UAlert
          v-if="hasInvalidEndDate"
          color="error"
          variant="subtle"
          role="alert"
          description="Das Enddatum muss nach dem Beginn liegen."
        />
      </template>
    </fieldset>
    <p v-if="review">
      Bestätige, dass der Vertrag bereits unterzeichnet wurde und das ausgewählte PDF zur Lehrkraft gehört.
    </p>
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <div class="flex flex-wrap gap-2">
      <UButton type="submit" :disabled="busy || !draft.version || hasInvalidEndDate">{{
        review ? 'Vertrag registrieren' : 'Daten prüfen'
      }}</UButton>
      <UButton v-if="review" color="neutral" variant="outline" :disabled="busy" @click="review = false"
        >Zurück</UButton
      >
      <UButton v-else color="neutral" variant="outline" :disabled="busy" @click="emit('close')"
        >Schließen</UButton
      >
    </div>
  </form>
</template>
