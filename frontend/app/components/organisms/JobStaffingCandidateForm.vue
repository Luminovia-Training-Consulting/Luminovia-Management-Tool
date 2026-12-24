<script setup lang="ts">
import { computed } from 'vue'
import { eligibility, matchReasons, type Booking, type Candidate } from '~/lib/job-staffing'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { cn } from '~/lib/utils'

const search = defineModel<string>('search', { required: true })
const chosen = defineModel<string>('chosen', { required: true })
const reason = defineModel<string>('reason', { required: true })
const exception = defineModel<boolean>('exception', { required: true })

const props = defineProps<{
  replacement?: Booking
  people: Candidate[]
  selected?: Candidate
  blockingReasons?: readonly string[]
  loading: boolean
  submitting: boolean
  pending: boolean
  canSubmit: boolean
}>()

const emit = defineEmits<{
  lookup: []
  submit: []
  reset: []
  retry: []
}>()

const filteredPeople = computed(() => {
  const needle = search.value.trim().toLocaleLowerCase('de')
  if (!needle) return props.people
  return props.people.filter((person) => person.name.toLocaleLowerCase('de').includes(needle))
})

const selectPeople = computed(() => {
  if (props.selected && !filteredPeople.value.some((person) => person.id === props.selected?.id)) {
    return [props.selected, ...filteredPeople.value]
  }
  return filteredPeople.value
})

const personItems = computed<PortalSelectItem[]>(() => [
  selectItem('Bitte auswählen', ''),
  ...selectPeople.value.map((person) =>
    selectItem(`${person.name} · ${eligibility[person.eligibility] || 'Nicht zuweisbar'}`, person.id),
  ),
])

const allUnavailable = computed(
  () =>
    !props.loading &&
    props.people.length > 0 &&
    !props.blockingReasons?.length &&
    props.people.every((person) => person.eligibility === 'unavailable'),
)

function eligibilityColor(status: string): 'success' | 'warning' | 'error' | 'neutral' {
  if (status === 'eligible') return 'success'
  if (status === 'exception_available') return 'warning'
  if (
    status === 'conflict' ||
    status === 'prerequisite_missing' ||
    status === 'terms_changed' ||
    status === 'quote_unavailable' ||
    status === 'not_eligible'
  ) {
    return 'error'
  }
  return 'neutral'
}

function formatQuote(quote: NonNullable<Candidate['quote']>) {
  return `${quote.total_amount.toLocaleString('de-DE', { minimumFractionDigits: 2 })} ${quote.currency}`
}

function formatMatchReasons(tags?: string[]) {
  if (!tags?.length) return ''
  return tags
    .map((tag) => matchReasons[tag])
    .filter(Boolean)
    .join(' · ')
}
</script>

<template>
  <form @submit.prevent="emit('submit')">
    <fieldset class="grid min-w-0 gap-3">
      <legend class="mb-2 font-semibold">
        {{ replacement ? 'Vertretung für ' + replacement.lecturer_name : 'Lehrkraft zuweisen' }}
      </legend>
      <p>
        Die Zuweisung umfasst alle Termine des Auftrags. Verfügbarkeit und Konditionen werden bei Bestätigung
        geprüft.
      </p>
      <UAlert v-if="blockingReasons?.length" color="warning" variant="subtle" role="status">
        <template #description>
          <p class="font-medium">Zuweisung derzeit blockiert:</p>
          <ul class="mt-1 list-disc space-y-0.5 pl-4">
            <li v-for="item in blockingReasons" :key="item">{{ item }}</li>
          </ul>
        </template>
      </UAlert>
      <label class="grid gap-1">
        Lehrkraft suchen
        <UInput
          :model-value="search"
          maxlength="200"
          placeholder="Nach Namen filtern oder serverweit suchen …"
          class="w-full"
          @update:model-value="search = String($event ?? '')"
          @keydown.enter.prevent="emit('lookup')"
        />
      </label>
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        :loading="loading"
        :disabled="submitting || loading"
        @click="emit('lookup')"
      >
        {{ loading ? 'Kandidaten werden geladen …' : 'Kandidaten laden' }}
      </UButton>
      <p v-if="loading" role="status" class="flex items-center gap-2 text-sm text-muted-foreground">
        <UIcon name="i-lucide-loader-circle" class="size-4 animate-spin" aria-hidden="true" />
        Lehrkräfte werden geladen …
      </p>
      <UAlert
        v-if="allUnavailable"
        color="info"
        variant="subtle"
        role="status"
        description="Alle geladenen Lehrkräfte sind aktuell als „Nicht verfügbar“ markiert. Prüfe Annahmefrist, Kurstermine sowie Vertrags- und Verfügbarkeitsdaten."
      />
      <template v-if="!loading || people.length">
        <label v-if="selectPeople.length" class="grid gap-1">
          Lehrkraft
          <USelect
            :model-value="toSelectValue(chosen)"
            :items="personItems"
            name="lecturer"
            aria-label="Lehrkraft"
            :disabled="submitting || pending"
            class="w-full"
            @update:model-value="chosen = fromSelectValue($event)"
          />
        </label>
        <ul v-if="filteredPeople.length" class="grid max-h-64 gap-2 overflow-y-auto pr-0.5" role="list">
          <li v-for="person in filteredPeople" :key="person.id">
            <UButton
              type="button"
              color="neutral"
              variant="outline"
              :disabled="submitting || pending"
              :aria-pressed="chosen === person.id"
              :class="
                cn(
                  'h-auto w-full flex-col items-start gap-1.5 px-3 py-2.5 text-left font-normal whitespace-normal',
                  chosen === person.id && 'border-primary bg-primary/5 ring-2 ring-primary/40',
                )
              "
              @click="chosen = person.id"
            >
              <span class="flex w-full flex-wrap items-center justify-between gap-2">
                <span class="font-medium wrap-anywhere">{{ person.name }}</span>
                <UBadge :color="eligibilityColor(person.eligibility)" variant="subtle">
                  {{ eligibility[person.eligibility] || 'Nicht zuweisbar' }}
                </UBadge>
              </span>
              <span
                v-if="formatMatchReasons(person.match_reasons) || person.quote"
                class="flex w-full flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground"
              >
                <span>{{ formatMatchReasons(person.match_reasons) }}</span>
                <span v-if="person.quote" class="font-medium text-foreground tabular-nums">
                  {{ formatQuote(person.quote) }}
                </span>
              </span>
            </UButton>
          </li>
        </ul>
        <p v-else-if="!loading" class="text-sm text-muted-foreground">
          {{
            people.length
              ? 'Keine passenden Lehrkräfte im geladenen Ergebnis. Mit „Kandidaten laden“ auf dem Server suchen.'
              : 'Keine Personen gefunden.'
          }}
        </p>
      </template>
      <div v-if="selected" class="grid gap-2 rounded-lg border border-hairline bg-surface-muted/40 p-3">
        <strong>{{ selected.name }}</strong>
        <p>
          {{ eligibility[selected.eligibility] || 'Nicht zuweisbar' }} · Konditionen
          {{ selected.terms_version }}
        </p>
        <p v-if="selected.quote" class="tabular-nums">Gesamt · {{ formatQuote(selected.quote) }}</p>
        <p v-if="formatMatchReasons(selected.match_reasons)">
          {{ formatMatchReasons(selected.match_reasons) }}
        </p>
        <label v-if="replacement" class="grid gap-1">
          Wechsel begründen
          <UTextarea
            :model-value="reason"
            minlength="5"
            maxlength="1000"
            required
            :disabled="submitting"
            class="w-full"
            @update:model-value="reason = String($event ?? '')"
          />
        </label>
        <UButton
          v-if="!replacement && selected.eligibility === 'exception_available'"
          type="button"
          color="neutral"
          variant="outline"
          role="checkbox"
          class="whitespace-normal"
          :disabled="submitting || pending"
          :aria-checked="exception"
          @click="exception = !exception"
        >
          {{ exception ? '✓ ' : '' }}Zwangsweise zuweisen (Vertragsausnahme bestätigen)
        </UButton>
      </div>
    </fieldset>
    <div class="mt-3 grid gap-2">
      <UButton
        type="submit"
        color="primary"
        variant="solid"
        :disabled="submitting || loading || (!pending && !canSubmit)"
      >
        {{
          pending
            ? 'Gleiche Anfrage wiederholen'
            : replacement
              ? 'Wechsel bestätigen'
              : 'Zuweisung bestätigen'
        }}
      </UButton>
      <UButton
        v-if="!pending"
        type="button"
        color="neutral"
        variant="outline"
        :disabled="submitting"
        @click="emit('reset')"
      >
        Abbrechen
      </UButton>
      <UButton
        v-else
        type="button"
        color="neutral"
        variant="outline"
        :disabled="submitting || loading"
        @click="emit('retry')"
      >
        Stand neu laden
      </UButton>
    </div>
  </form>
</template>
