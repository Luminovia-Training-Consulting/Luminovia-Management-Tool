<script setup lang="ts">
import { computed, ref } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import PortalFilePicker from '~/components/atoms/PortalFilePicker.vue'
import type { EnrolmentCandidate } from '~/lib/course-enrolments'
import { buildCsv } from '~/lib/csv-export'
import { saveBlob } from '~/lib/document-download'
import { safeRandomUuid } from '~/lib/random-uuid'

const props = defineProps<{
  academy: boolean
  canInviteCompany: boolean
  candidates: readonly EnrolmentCandidate[]
  candidatesLoading: boolean
  busy: boolean
  inviting: boolean
  disabled: boolean
  importError: string
  importSummary: string
}>()

const emit = defineEmits<{
  search: [query: string]
  enrol: [candidate: EnrolmentCandidate]
  importFile: [file: File]
  inviteCompany: [payload: { email: string; displayName: string; idempotencyKey: string }]
}>()

const open = ref(false)
const searchInput = ref('')
const selectedId = ref('')
const searched = ref(false)

const inviteEmail = ref('')
const inviteName = ref('')
const inviteKey = ref(safeRandomUuid())

const candidateItems = computed(() =>
  props.candidates.map((candidate) => ({
    label: `${candidate.display_name} · ${candidate.luminovia_user_id}`,
    value: candidate.user_id,
  })),
)
const selectedCandidate = computed(() =>
  props.candidates.find((candidate) => candidate.user_id === selectedId.value),
)

function onToggle(next: boolean) {
  open.value = next
  if (next && !searched.value) {
    searched.value = true
    emit('search', '')
  }
}

function submitSearch() {
  searched.value = true
  selectedId.value = ''
  emit('search', searchInput.value.trim())
}

function downloadImportTemplate() {
  const csv = buildCsv(['luminovia_user_id'], [['LV-0000-0000-0000-0000-0001']])
  saveBlob(new Blob([csv], { type: 'text/csv;charset=utf-8' }), 'course-participants.csv')
}

function submitInvite() {
  if (!inviteEmail.value.trim() || !inviteName.value.trim()) return
  emit('inviteCompany', {
    email: inviteEmail.value.trim(),
    displayName: inviteName.value.trim(),
    idempotencyKey: inviteKey.value,
  })
  inviteEmail.value = ''
  inviteName.value = ''
  inviteKey.value = safeRandomUuid()
}
</script>

<template>
  <PortalDisclosure
    :open="open"
    label="Teilnehmende hinzufügen & importieren"
    content-class="grid gap-5 pt-3"
    @toggle="onToggle"
  >
    <div class="grid gap-3">
      <form class="flex flex-wrap items-end gap-2" @submit.prevent="submitSearch">
        <UFormField
          :label="academy ? 'Nach Name oder Benutzer-ID suchen' : 'Nach Name oder Luminovia User ID suchen'"
          class="min-w-56 flex-1"
        >
          <UInput
            v-model="searchInput"
            type="search"
            maxlength="120"
            class="w-full"
            :disabled="busy || disabled"
          />
        </UFormField>
        <UButton
          type="submit"
          color="neutral"
          variant="outline"
          icon="i-lucide-search"
          class="rounded-full"
          :loading="candidatesLoading"
          :disabled="busy || disabled"
        >
          Suchen
        </UButton>
      </form>

      <p v-if="searched && !candidatesLoading && !candidates.length" class="text-xs text-muted">
        {{
          academy
            ? 'Keine aktiven Teilnehmenden gefunden.'
            : 'Keine verfügbaren Firmenteilnehmenden gefunden. Neue Personen müssen zuerst ihre Firmenzuordnung bestätigen.'
        }}
      </p>

      <div v-else-if="candidates.length" class="flex flex-wrap items-end gap-2">
        <UFormField
          label="Teilnehmende Person"
          :hint="
            candidates.length === 100
              ? 'Verfeinere die Suche, falls die Person nicht in den ersten 100 Treffern erscheint.'
              : undefined
          "
          class="min-w-60 flex-1"
        >
          <USelect
            :model-value="selectedId || undefined"
            :items="candidateItems"
            value-key="value"
            label-key="label"
            placeholder="Person auswählen"
            class="w-full"
            :disabled="busy || disabled"
            @update:model-value="(val) => (selectedId = typeof val === 'string' ? val : '')"
          />
        </UFormField>
        <UButton
          color="primary"
          variant="solid"
          icon="i-lucide-user-plus"
          class="rounded-full"
          :disabled="!selectedCandidate || busy || disabled"
          @click="selectedCandidate && emit('enrol', selectedCandidate)"
        >
          Anmelden
        </UButton>
      </div>
    </div>

    <USeparator />

    <div class="grid gap-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h4 class="font-semibold">Teilnehmende per Datei importieren</h4>
        <UButton
          color="neutral"
          variant="outline"
          size="xs"
          icon="i-lucide-download"
          class="rounded-full"
          @click="downloadImportTemplate"
        >
          Vorlage (CSV)
        </UButton>
      </div>
      <p class="text-xs text-muted">
        Spalte <code>luminovia_user_id</code> (Format <code>LV-XXXX-XXXX-XXXX-XXXX-XXXX</code>).
      </p>
      <PortalFilePicker
        label="Teilnehmerliste (CSV, XLSX, JSON)"
        accept=".csv,.xlsx,.json"
        :disabled="busy || disabled"
        @select="(file) => emit('importFile', file)"
      />
      <UAlert v-if="importError" color="error" variant="soft" role="alert" :description="importError" />
      <UAlert
        v-if="importSummary"
        color="success"
        variant="soft"
        role="status"
        :description="importSummary"
      />
    </div>

    <template v-if="canInviteCompany">
      <USeparator />
      <form class="grid gap-3" @submit.prevent="submitInvite">
        <h4 class="font-semibold">Neue Person über Firma einladen</h4>
        <p class="text-xs text-muted">
          Erstellt eine Einladungsanfrage für diesen Kurs über den Akademie-Einladungsdienst.
        </p>
        <div class="grid gap-3 sm:grid-cols-2">
          <UFormField label="Name">
            <UInput
              v-model="inviteName"
              maxlength="120"
              required
              class="w-full"
              :disabled="inviting || disabled"
            />
          </UFormField>
          <UFormField label="E-Mail-Adresse">
            <UInput
              v-model="inviteEmail"
              type="email"
              maxlength="254"
              required
              class="w-full"
              :disabled="inviting || disabled"
            />
          </UFormField>
        </div>
        <div class="flex justify-start">
          <UButton
            type="submit"
            color="primary"
            variant="soft"
            icon="i-lucide-mail-plus"
            class="rounded-full"
            :loading="inviting"
            :disabled="disabled || !inviteEmail.trim() || !inviteName.trim()"
          >
            Einladung anfragen
          </UButton>
        </div>
      </form>
    </template>
  </PortalDisclosure>
</template>
