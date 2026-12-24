<script setup lang="ts">
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import {
  formatSubstitutionAmount,
  formatSubstitutionTime,
  type JobSubstitution,
} from '~/lib/job-substitutions'

const props = defineProps<{
  acceptTarget?: JobSubstitution
  substitutionActingId: string
  proposeOpen: boolean
  proposeCandidates: ReadonlyArray<{ id: string; display_name: string }>
  proposeCandidatesLoading: boolean
  proposeCandidatesSearched: boolean
  proposeBusy: boolean
  proposeError: string
  selectedTitle?: string
}>()

const acceptTerms = defineModel<boolean>('acceptTerms', { required: true })
const proposeSearch = defineModel<string>('proposeSearch', { required: true })
const proposeSelectedUserId = defineModel<string>('proposeSelectedUserId', { required: true })
const proposeReason = defineModel<string>('proposeReason', { required: true })

const emit = defineEmits<{
  closeAccept: []
  confirmAccept: [item: JobSubstitution, acceptedTerms: boolean]
  closePropose: []
  searchCandidates: []
  submitProposal: []
}>()

const acceptAmount = computed(() =>
  props.acceptTarget
    ? formatSubstitutionAmount(props.acceptTarget.quote.total_amount, props.acceptTarget.quote.currency, null)
    : null,
)
</script>

<template>
  <UModal
    :open="!!acceptTarget"
    :dismissible="!substitutionActingId"
    :close="!substitutionActingId"
    title="Vertretung verbindlich annehmen"
    :description="acceptTarget?.quote.title || 'Vertretungsanfrage'"
    @update:open="!$event && !substitutionActingId && emit('closeAccept')"
  >
    <template #body>
      <div v-if="acceptTarget" class="grid gap-3 text-sm">
        <p v-if="acceptTarget.quote.customer_name" class="text-muted-foreground">
          {{ acceptTarget.quote.customer_name }}
        </p>
        <p v-if="acceptAmount" class="font-medium tabular-nums">Gesamtbetrag: {{ acceptAmount }}</p>
        <ul v-if="acceptTarget.quote.sessions.length" class="grid gap-1 text-xs text-muted-foreground">
          <li v-for="(slot, idx) in acceptTarget.quote.sessions.slice(0, 5)" :key="idx" class="tabular-nums">
            {{ formatSubstitutionTime(acceptTarget.quote.time_zone, slot.starts_at, slot.ends_at) }}
          </li>
        </ul>
        <UCheckbox
          :model-value="acceptTerms"
          :disabled="!!substitutionActingId"
          label="Ich akzeptiere die Konditionen und Termine dieser Vertretung verbindlich."
          @update:model-value="acceptTerms = $event === true"
        />
      </div>
    </template>
    <template #footer>
      <div class="flex flex-wrap justify-end gap-2">
        <UButton
          color="neutral"
          variant="outline"
          :disabled="!!substitutionActingId"
          @click="emit('closeAccept')"
        >
          Abbrechen
        </UButton>
        <UButton
          color="primary"
          variant="solid"
          :disabled="!acceptTerms || !!substitutionActingId"
          @click="acceptTarget && emit('confirmAccept', acceptTarget, acceptTerms)"
        >
          Verbindlich annehmen
        </UButton>
      </div>
    </template>
  </UModal>

  <UModal
    :open="proposeOpen"
    :dismissible="!proposeBusy"
    :close="!proposeBusy"
    title="Direkte Vertretung vorschlagen"
    :description="selectedTitle"
    :ui="{ content: 'max-h-[90dvh] w-[min(42rem,calc(100%-2rem))] sm:max-w-none' }"
    @update:open="!$event && !proposeBusy && emit('closePropose')"
  >
    <template #body>
      <form class="grid gap-4 text-sm" @submit.prevent="emit('submitProposal')">
        <div class="flex flex-wrap items-end gap-2">
          <label class="grid min-w-44 flex-1 gap-1 text-xs font-medium text-muted-foreground">
            Kollegin oder Kollege suchen
            <SearchField
              v-model="proposeSearch"
              label="Kollegin oder Kollege suchen"
              maxlength="120"
              placeholder="Name eingeben …"
              :disabled="proposeBusy"
              @keydown.enter.prevent="emit('searchCandidates')"
            />
          </label>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            :disabled="proposeCandidatesLoading || proposeBusy"
            @click="emit('searchCandidates')"
          >
            Suchen
          </UButton>
        </div>
        <AsyncState v-if="proposeCandidatesLoading" state="loading" />
        <p
          v-else-if="proposeCandidatesSearched && !proposeCandidates.length"
          class="text-xs text-muted-foreground"
        >
          Keine verfügbaren Lehrkräfte für diesen Einsatz gefunden.
        </p>
        <ul v-else-if="proposeCandidates.length" class="grid max-h-48 gap-1.5 overflow-y-auto">
          <li v-for="candidate in proposeCandidates" :key="candidate.id">
            <UButton
              type="button"
              :color="proposeSelectedUserId === candidate.id ? 'primary' : 'neutral'"
              :variant="proposeSelectedUserId === candidate.id ? 'solid' : 'outline'"
              :class="
                proposeSelectedUserId === candidate.id
                  ? 'w-full justify-start bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110'
                  : 'w-full justify-start'
              "
              :disabled="proposeBusy"
              @click="proposeSelectedUserId = candidate.id"
            >
              {{ candidate.display_name }}
            </UButton>
          </li>
        </ul>
        <label class="grid gap-1 text-xs font-medium text-muted-foreground">
          Begründung (mindestens 5 Zeichen)
          <UTextarea
            v-model="proposeReason"
            :rows="3"
            maxlength="1000"
            required
            :disabled="proposeBusy"
            class="w-full"
          />
        </label>
        <UAlert v-if="proposeError" color="error" variant="subtle" role="alert" :description="proposeError" />
        <div class="flex flex-wrap justify-end gap-2">
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            :disabled="proposeBusy"
            @click="emit('closePropose')"
          >
            Abbrechen
          </UButton>
          <UButton
            type="submit"
            color="primary"
            variant="solid"
            :disabled="proposeBusy || !proposeSelectedUserId || proposeReason.trim().length < 5"
          >
            {{ proposeBusy ? 'Wird gesendet …' : 'Anfrage senden' }}
          </UButton>
        </div>
      </form>
    </template>
  </UModal>
</template>
