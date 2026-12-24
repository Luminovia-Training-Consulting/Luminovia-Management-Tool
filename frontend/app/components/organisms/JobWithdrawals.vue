<script setup lang="ts">
import { Download } from 'lucide-vue-next'
import { computed, ref } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { downloadCsv } from '~/lib/csv-export'
import type { WithdrawalCase } from '~/lib/job-board'

const props = defineProps<{
  preferred?: string
  items: WithdrawalCase[]
  limited: boolean
  busy: boolean
  failed: boolean
}>()
defineEmits<{ close: []; decide: [row: WithdrawalCase, approve: boolean, reason: string] }>()
const selected = ref(props.items.some((r) => r.id === props.preferred) ? props.preferred! : '')
const reason = ref('')
const choice = ref('')
const search = ref('')

const filteredItems = computed(() => {
  const needle = search.value.trim().toLocaleLowerCase('de-DE')
  if (!needle) return props.items
  return props.items.filter((row) =>
    [row.job_title, row.lecturer_name, row.reason].some((text) =>
      text.toLocaleLowerCase('de-DE').includes(needle),
    ),
  )
})

function toggle(id: string) {
  selected.value = id
  reason.value = choice.value = ''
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
  <Dialog
    open
    title="Rückgaben prüfen"
    class="max-h-[92dvh] w-[min(48rem,calc(100%-2rem))]"
    @update:open="!$event && !busy && $emit('close')"
  >
    <p v-if="limited" class="text-sm text-muted-foreground">
      Die Ansicht berücksichtigt bis zu 200 Anträge. Offene Anträge werden zuerst geladen.
    </p>
    <div v-if="items.length" class="mb-3 flex flex-wrap items-center gap-2">
      <SearchField
        v-model="search"
        class="min-w-0 flex-1"
        label="Rückgaben durchsuchen"
        placeholder="Auftrag, Lehrkraft oder Begründung suchen…"
      />
      <Button
        type="button"
        variant="outline"
        size="sm"
        shape="pill"
        :disabled="!filteredItems.length"
        @click="exportCsv"
      >
        <Download class="size-4" aria-hidden="true" />
        CSV-Export
      </Button>
    </div>
    <p v-if="!items.length">Keine offenen Rückgaben zur Prüfung.</p>
    <p v-else-if="!filteredItems.length" class="text-sm text-muted-foreground">
      Keine passenden Rückgaben gefunden.
    </p>
    <ul v-else class="divide-y">
      <li v-for="row in filteredItems" :key="row.id" class="space-y-2 py-4 text-sm wrap-anywhere">
        <h3 class="font-semibold">{{ row.job_title }}</h3>
        <p>{{ row.lecturer_name }} · {{ new Date(row.created_at).toLocaleDateString('de-DE') }}</p>
        <p class="whitespace-pre-line">{{ row.reason }}</p>
        <Button v-if="selected !== row.id" variant="outline" :disabled="busy" @click="toggle(row.id)"
          >Antrag prüfen</Button
        >
        <form v-else class="space-y-3" @submit.prevent="$emit('decide', row, choice === 'approve', reason)">
          <label class="grid gap-1"
            >Entscheidung<Select v-model="choice" required :disabled="busy"
              ><option value="">Bitte auswählen</option>
              <option value="approve">Genehmigen und Termine freigeben</option>
              <option value="reject">Ablehnen</option></Select
            ></label
          >
          <label class="grid gap-1"
            >Begründung (mindestens 5 Zeichen)<Textarea
              v-model="reason"
              minlength="5"
              maxlength="1000"
              :disabled="busy"
              required
          /></label>
          <div class="flex flex-wrap gap-2">
            <Button type="submit" :disabled="busy || !choice || reason.trim().length < 5"
              >Entscheidung bestätigen</Button
            >
            <Button type="button" variant="ghost" :disabled="busy" @click="toggle('')">Abbrechen</Button>
          </div>
          <Alert v-if="failed" tone="destructive" role="alert">
            Entscheidung nicht bestätigt. Bitte lade die Rückgaben neu.
          </Alert>
        </form>
      </li>
    </ul>
  </Dialog>
</template>
