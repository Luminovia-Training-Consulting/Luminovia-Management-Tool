<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { downloadCsv } from '~/lib/csv-export'
import type { WithdrawalCase } from '~/lib/job-board'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'

const props = defineProps<{
  preferred?: string
  items: WithdrawalCase[]
  limited: boolean
  busy: boolean
  failed: boolean
}>()
const emit = defineEmits<{
  close: []
  reload: []
  decide: [row: WithdrawalCase, approve: boolean, reason: string]
}>()
const selected = ref(props.items.some((r) => r.id === props.preferred) ? props.preferred! : '')
const reason = ref('')
const choice = ref('')
const search = ref('')
const submittedId = ref('')

const decisionItems: PortalSelectItem[] = [
  selectItem('Bitte auswählen', ''),
  selectItem('Genehmigen und Termine freigeben', 'approve'),
  selectItem('Ablehnen', 'reject'),
]

const filteredItems = computed(() => {
  const needle = search.value.trim().toLocaleLowerCase('de-DE')
  if (!needle) return props.items
  return props.items.filter((row) =>
    [row.job_title, row.lecturer_name, row.reason].some((text) =>
      text.toLocaleLowerCase('de-DE').includes(needle),
    ),
  )
})

watch(
  () => props.items,
  (next) => {
    if (selected.value && !next.some((row) => row.id === selected.value)) {
      selected.value = ''
      reason.value = ''
      choice.value = ''
    }
    if (submittedId.value && !next.some((row) => row.id === submittedId.value)) {
      submittedId.value = ''
    }
  },
)

watch(
  () => [props.busy, props.failed] as const,
  ([isBusy, hasFailed], [wasBusy]) => {
    if (wasBusy && !isBusy && !hasFailed && submittedId.value) {
      if (selected.value === submittedId.value) {
        selected.value = ''
        reason.value = ''
        choice.value = ''
      }
      submittedId.value = ''
    }
  },
)

function toggle(id: string) {
  selected.value = id
  reason.value = choice.value = ''
}

function submitDecision(row: WithdrawalCase) {
  if (props.busy || !choice.value || reason.value.trim().length < 5) return
  submittedId.value = row.id
  emit('decide', row, choice.value === 'approve', reason.value)
}

function exportCsv() {
  if (!filteredItems.value.length) return
  downloadCsv(
    'luminovia-rueckgaben.csv',
    ['Auftrag', 'Lehrkraft', 'Datum', 'Begründung', 'Status', 'ID'],
    filteredItems.value.map((row) => [
      row.job_title,
      row.lecturer_name,
      new Date(row.created_at).toLocaleDateString('de-DE'),
      row.reason,
      row.status,
      row.id,
    ]),
  )
}
</script>
<template>
  <UModal
    open
    title="Rückgaben prüfen"
    description="Offene und bereits bearbeitete Rückgabeanträge zu Aufträgen prüfen."
    :dismissible="!busy"
    :ui="{
      content: 'max-h-[92dvh] w-[min(48rem,calc(100%-2rem))] max-w-3xl',
      body: 'min-h-0 flex-1 overflow-y-auto',
    }"
    @update:open="!$event && !busy && emit('close')"
  >
    <template #body>
      <p v-if="limited" class="mb-3 text-sm text-muted">
        Die Ansicht berücksichtigt bis zu 200 Anträge. Offene Anträge werden zuerst geladen.
      </p>
      <div class="mb-3 flex flex-wrap items-center gap-2">
        <SearchField
          v-if="items.length"
          v-model="search"
          class="min-w-0 flex-1"
          label="Rückgaben durchsuchen"
          placeholder="Auftrag, Lehrkraft oder Begründung suchen…"
        />
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-refresh-cw"
          :ui="{ leadingIcon: busy ? 'animate-spin' : '' }"
          class="rounded-full"
          :disabled="busy"
          @click="emit('reload')"
        >
          Neu laden
        </UButton>
        <UButton
          v-if="items.length"
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          :disabled="!filteredItems.length"
          @click="exportCsv"
        >
          CSV-Export
        </UButton>
      </div>
      <p v-if="!items.length">Keine offenen Rückgaben zur Prüfung.</p>
      <p v-else-if="!filteredItems.length" class="text-sm text-muted">Keine passenden Rückgaben gefunden.</p>
      <ul v-else class="divide-y">
        <li v-for="row in filteredItems" :key="row.id" class="space-y-2 py-4 text-sm wrap-anywhere">
          <h3 class="font-semibold">{{ row.job_title }}</h3>
          <p>{{ row.lecturer_name }} · {{ new Date(row.created_at).toLocaleDateString('de-DE') }}</p>
          <p class="whitespace-pre-line">{{ row.reason }}</p>
          <UButton
            v-if="selected !== row.id"
            color="neutral"
            variant="outline"
            :disabled="busy"
            @click="toggle(row.id)"
          >
            Antrag prüfen
          </UButton>
          <form v-else class="space-y-3" @submit.prevent="submitDecision(row)">
            <label class="grid gap-1">
              Entscheidung
              <USelect
                :model-value="toSelectValue(choice)"
                :items="decisionItems"
                name="decision"
                required
                :disabled="busy"
                class="w-full"
                @update:model-value="choice = fromSelectValue($event)"
              />
            </label>
            <label class="grid gap-1">
              Begründung (mindestens 5 Zeichen)
              <UTextarea
                :model-value="reason"
                minlength="5"
                maxlength="1000"
                :disabled="busy"
                required
                class="w-full"
                @update:model-value="reason = String($event ?? '')"
              />
            </label>
            <div class="flex flex-wrap gap-2">
              <UButton
                type="submit"
                color="primary"
                variant="solid"
                :disabled="busy || !choice || reason.trim().length < 5"
              >
                Entscheidung bestätigen
              </UButton>
              <UButton type="button" color="neutral" variant="ghost" :disabled="busy" @click="toggle('')">
                Abbrechen
              </UButton>
            </div>
            <UAlert
              v-if="failed"
              color="error"
              variant="subtle"
              role="alert"
              description="Entscheidung nicht bestätigt. Bitte lade die Rückgaben neu."
            />
          </form>
        </li>
      </ul>
    </template>
  </UModal>
</template>
