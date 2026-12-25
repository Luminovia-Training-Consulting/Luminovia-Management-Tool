<script setup lang="ts">
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { AssignmentChange } from '~/lib/assignment-changes'

defineProps<{
  open: boolean
  busy: boolean
  loading: boolean
  error: string
  note: string
  eligibleWithdrawals: readonly AssignmentChange[]
  skippedWithdrawCount: number
}>()

const emit = defineEmits<{
  close: []
  'update:note': [value: string]
  confirm: []
}>()
</script>

<template>
  <UModal
    :open="open"
    :dismissible="!busy"
    title="Eigene Änderungsanträge zurückziehen"
    description="Es werden nur Anträge zurückgezogen, für die du zum Rückzug berechtigt bist."
    :ui="{
      content: 'w-[min(32rem,calc(100%-2rem))] max-w-none border-t-[3px] border-t-primary/70',
      header: 'surface-hero tone-blue',
      body: 'min-h-0 flex-1 overflow-y-auto overscroll-contain p-5',
      footer: 'rounded-b-2xl border-t border-hairline bg-surface-muted/35 px-5 py-4',
    }"
    @update:open="!$event && !busy && emit('close')"
  >
    <template #body>
      <div class="grid gap-3 text-sm">
        <AsyncState v-if="loading" state="loading" />
        <template v-else>
          <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
          <UAlert
            v-if="!eligibleWithdrawals.length"
            color="info"
            variant="subtle"
            role="status"
            description="Keiner der ausgewählten Anträge kann von dir zurückgezogen werden."
          />
          <template v-else>
            <p>
              <strong>{{ eligibleWithdrawals.length }}</strong>
              {{ eligibleWithdrawals.length === 1 ? 'Antrag kann' : 'Anträge können' }} zurückgezogen werden.
              <span v-if="skippedWithdrawCount > 0" class="text-muted">
                ({{ skippedWithdrawCount }} übersprungen)
              </span>
            </p>
            <ul
              class="max-h-40 space-y-1 overflow-y-auto rounded-lg border border-hairline bg-surface-muted/40 p-3 text-xs"
            >
              <li v-for="detail in eligibleWithdrawals" :key="detail.id" class="truncate">
                {{ detail.original.title }}
              </li>
            </ul>
            <label class="grid gap-1">
              Begründung (mindestens 5 Zeichen)
              <UTextarea
                :model-value="note"
                :rows="3"
                minlength="5"
                maxlength="2000"
                :disabled="busy"
                placeholder="Warum werden die Anträge zurückgezogen?"
                class="w-full"
                @update:model-value="emit('update:note', String($event ?? ''))"
              />
            </label>
          </template>
        </template>
      </div>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton color="neutral" variant="ghost" :disabled="busy" @click="emit('close')">Abbrechen</UButton>
        <UButton
          v-if="eligibleWithdrawals.length"
          color="error"
          variant="solid"
          :disabled="busy || loading || Array.from(note.trim()).length < 5"
          @click="emit('confirm')"
        >
          {{ eligibleWithdrawals.length }} zurückziehen
        </UButton>
      </div>
    </template>
  </UModal>
</template>
