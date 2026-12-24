<script setup lang="ts">
import { Loader2 } from 'lucide-vue-next'
import { computed } from 'vue'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { eligibility, matchReasons, type Booking, type Candidate } from '~/lib/job-staffing'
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

const allUnavailable = computed(
  () =>
    !props.loading &&
    props.people.length > 0 &&
    !props.blockingReasons?.length &&
    props.people.every((person) => person.eligibility === 'unavailable'),
)

function eligibilityVariant(status: string): 'success' | 'warning' | 'destructive' | 'secondary' {
  if (status === 'eligible') return 'success'
  if (status === 'exception_available') return 'warning'
  if (
    status === 'conflict' ||
    status === 'prerequisite_missing' ||
    status === 'terms_changed' ||
    status === 'quote_unavailable' ||
    status === 'not_eligible'
  ) {
    return 'destructive'
  }
  return 'secondary'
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
      <Alert v-if="blockingReasons?.length" tone="warning">
        <p class="font-medium">Zuweisung derzeit blockiert:</p>
        <ul class="mt-1 list-disc space-y-0.5 pl-4">
          <li v-for="item in blockingReasons" :key="item">{{ item }}</li>
        </ul>
      </Alert>
      <label class="grid gap-1">
        Lehrkraft suchen
        <Input
          v-model="search"
          maxlength="200"
          placeholder="Nach Namen filtern oder serverweit suchen …"
          @keydown.enter.prevent="emit('lookup')"
        />
      </label>
      <Button type="button" variant="outline" :disabled="submitting || loading" @click="emit('lookup')">
        <Loader2 v-if="loading" class="size-4 animate-spin" aria-hidden="true" />
        {{ loading ? 'Kandidaten werden geladen …' : 'Kandidaten laden' }}
      </Button>
      <p v-if="loading" role="status" class="flex items-center gap-2 text-sm text-muted-foreground">
        <Loader2 class="size-4 animate-spin" aria-hidden="true" />
        Lehrkräfte werden geladen …
      </p>
      <Alert v-if="allUnavailable" tone="info">
        Alle geladenen Lehrkräfte sind aktuell als „Nicht verfügbar“ markiert. Prüfe Annahmefrist, Kurstermine
        sowie Vertrags- und Verfügbarkeitsdaten.
      </Alert>
      <template v-if="!loading || people.length">
        <label v-if="selectPeople.length" class="grid gap-1">
          Lehrkraft
          <Select v-model="chosen" aria-label="Lehrkraft" :disabled="submitting || pending">
            <option value="">Bitte auswählen</option>
            <option v-for="person in selectPeople" :key="person.id" :value="person.id">
              {{ person.name }} · {{ eligibility[person.eligibility] || 'Nicht zuweisbar' }}
            </option>
          </Select>
        </label>
        <ul v-if="filteredPeople.length" class="grid max-h-64 gap-2 overflow-y-auto pr-0.5" role="list">
          <li v-for="person in filteredPeople" :key="person.id">
            <Button
              type="button"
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
                <Badge :variant="eligibilityVariant(person.eligibility)">
                  {{ eligibility[person.eligibility] || 'Nicht zuweisbar' }}
                </Badge>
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
            </Button>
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
          <Textarea v-model="reason" minlength="5" maxlength="1000" required :disabled="submitting" />
        </label>
        <Button
          v-if="!replacement && selected.eligibility === 'exception_available'"
          type="button"
          variant="outline"
          role="checkbox"
          class="whitespace-normal"
          :disabled="submitting || pending"
          :aria-checked="exception"
          @click="exception = !exception"
          >{{ exception ? '✓ ' : '' }}Zwangsweise zuweisen (Vertragsausnahme bestätigen)</Button
        >
      </div>
    </fieldset>
    <div class="mt-3 grid gap-2">
      <Button type="submit" :disabled="submitting || loading || (!pending && !canSubmit)">{{
        pending ? 'Gleiche Anfrage wiederholen' : replacement ? 'Wechsel bestätigen' : 'Zuweisung bestätigen'
      }}</Button>
      <Button v-if="!pending" type="button" variant="outline" :disabled="submitting" @click="emit('reset')"
        >Abbrechen</Button
      >
      <Button v-else type="button" variant="outline" :disabled="submitting || loading" @click="emit('retry')"
        >Stand neu laden</Button
      >
    </div>
  </form>
</template>
