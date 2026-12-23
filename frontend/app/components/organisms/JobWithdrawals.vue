<script setup lang="ts">
import { ref } from 'vue'
import type { WithdrawalCase } from '~/lib/job-board'
import Dialog from '~/components/ui/Dialog.vue'
import Button from '~/components/ui/Button.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'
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
function toggle(id: string) {
  selected.value = id
  reason.value = choice.value = ''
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
    <p v-if="!items.length">Keine offenen Rückgaben zur Prüfung.</p>
    <ul class="divide-y">
      <li v-for="row in items" :key="row.id" class="space-y-2 py-4 text-sm wrap-anywhere">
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
          <Button type="submit" :disabled="busy || !choice || reason.trim().length < 5"
            >Entscheidung bestätigen</Button
          >
          <Button variant="ghost" :disabled="busy" @click="toggle('')">Abbrechen</Button>
          <p v-if="failed" role="alert">Entscheidung nicht bestätigt. Bitte lade die Rückgaben neu.</p>
        </form>
      </li>
    </ul>
  </Dialog>
</template>
