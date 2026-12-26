<script setup lang="ts">
import { useRuntimeConfig } from '#app'
import { ref, shallowRef, watch, computed, onScopeDispose } from 'vue'
import { validZone } from '../../../shared/courses/dates'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ContractUpload from '~/components/molecules/ContractUpload.vue'
import { useDirtyGuard } from '~/composables/useDirtyGuard'
import { abortSignalAny } from '~/lib/abort-signal'
import { instant } from '~/lib/agenda-command'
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
import { readProfile } from '~/lib/profile'
import { safeRandomUuid } from '~/lib/random-uuid'
const props = defineProps<{
  ctx: CompanyContext
  records: Contract[]
  target?: string
  timeZone?: string
}>()
const emit = defineEmits<{ saved: []; close: [] }>()
const config = useRuntimeConfig().public
const controller = new AbortController()
const ctx = { ...props.ctx, signal: abortSignalAny([controller.signal, props.ctx.signal]) }
onScopeDispose(() => controller.abort())
function fallbackBrowserZone(): string {
  const resolved = Intl.DateTimeFormat().resolvedOptions().timeZone
  return validZone(resolved) ? resolved : 'UTC'
}
const zone = ref(props.timeZone && validZone(props.timeZone) ? props.timeZone : fallbackBrowserZone())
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
const saved = ref(false)
const draft = ref<ContractDraft>({ title: '', kind: 'master', parent: '', version: '', start: '', end: '' })
const snapshot = () => JSON.stringify({ selected: selected.value, draft: draft.value })
const initialSnapshot = ref(snapshot())
const isDirty = computed(() => !saved.value && snapshot() !== initialSnapshot.value)
useDirtyGuard(isDirty)
let autoFilledTitle = ''
const keys = new Map<string, string>()
watch(
  () => props.timeZone,
  (next) => {
    if (next && validZone(next)) zone.value = next
  },
)
if (!(props.timeZone && validZone(props.timeZone))) {
  void readProfile(ctx.client, ctx.session, ctx.signal)
    .then((profile) => {
      if (ctx.signal.aborted) return
      if (profile.time_zone && validZone(profile.time_zone) && !draft.value.start && !draft.value.end) {
        zone.value = profile.time_zone
      }
    })
    .catch(() => {
      // Fall back to device time zone if profile cannot be loaded.
    })
}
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
  try {
    const startMs = Date.parse(instant(draft.value.start, zone.value))
    const endMs = Date.parse(instant(draft.value.end, zone.value))
    return endMs <= startMs
  } catch {
    return draft.value.end <= draft.value.start
  }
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
      if (props.target && list.some((item) => item.id === props.target) && !selected.value) {
        selected.value = props.target
        initialSnapshot.value = snapshot()
      }
    } catch {
      if (!ctx.signal.aborted) failed.value = true
    }
  },
  { immediate: true },
)
watch(selected, async (user, _, cleanup) => {
  const ctrl = new AbortController()
  cleanup(() => ctrl.abort())
  const signal = abortSignalAny([ctrl.signal, ctx.signal])
  draft.value = { title: '', kind: 'master', parent: '', version: '', start: '', end: '' }
  autoFilledTitle = ''
  review.value = false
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
  if (!file) return
  const currentTitle = draft.value.title
  if (!currentTitle.trim() || currentTitle === autoFilledTitle) {
    const suggested = file.file_name.replace(/\.pdf$/i, '').slice(0, 200)
    draft.value.title = suggested
    autoFilledTitle = suggested
  }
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
    const toUtc = (value: string) => (value ? instant(value, zone.value) : '')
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
    const request = keys.get(key) ?? safeRandomUuid()
    keys.set(key, request)
    await registerContract(ctx, payload, request)
    if (!ctx.signal.aborted) {
      saved.value = true
      emit('saved')
    }
  } catch (cause) {
    if (!ctx.signal.aborted) {
      if (cause instanceof Error && cause.message === 'dates') {
        error.value = 'Das Enddatum muss nach dem Beginn liegen.'
      } else if (cause instanceof Error && cause.message === 'invalid_time') {
        error.value =
          'Bitte eine eindeutige Uhrzeit prüfen. Zeiten während der Zeitumstellung müssen eindeutig sein.'
      } else {
        error.value = 'Registrierung nicht bestätigt. Bitte prüfe die Vertragsdaten.'
      }
    }
  } finally {
    busy.value = false
  }
}
function close() {
  if (busy.value) return
  if (
    isDirty.value &&
    typeof window !== 'undefined' &&
    typeof window.confirm === 'function' &&
    !window.confirm('Es gibt ungespeicherte Änderungen. Möchten Sie diesen Dialog wirklich schließen?')
  ) {
    return
  }
  emit('close')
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
          type="button"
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
            >Beginn (Ortszeit · {{ zone }})<UInput
              v-model="draft.start"
              type="datetime-local"
              required
              class="w-full"
          /></label>
          <label class="grid gap-1"
            >Ende (Ortszeit · {{ zone }}, optional)<UInput
              v-model="draft.end"
              type="datetime-local"
              class="w-full"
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
      <UButton
        v-if="review"
        type="button"
        color="neutral"
        variant="outline"
        :disabled="busy"
        @click="review = false"
        >Zurück</UButton
      >
      <UButton v-else type="button" color="neutral" variant="outline" :disabled="busy" @click="close"
        >Schließen</UButton
      >
    </div>
  </form>
</template>
