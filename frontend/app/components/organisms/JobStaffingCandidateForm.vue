<script setup lang="ts">
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { eligibility, matchReasons, type Booking, type Candidate } from '~/lib/job-staffing'

const search = defineModel<string>('search', { required: true })
const chosen = defineModel<string>('chosen', { required: true })
const reason = defineModel<string>('reason', { required: true })
const exception = defineModel<boolean>('exception', { required: true })

defineProps<{
  replacement?: Booking
  people: Candidate[]
  selected?: Candidate
  term: string
  busy: boolean
  pending: boolean
  canSubmit: boolean
}>()

const emit = defineEmits<{
  lookup: []
  submit: []
  reset: []
  retry: []
}>()
</script>

<template>
  <form @submit.prevent="emit('submit')">
    <fieldset :disabled="busy || pending" class="grid min-w-0 gap-3">
      <legend class="mb-2 font-semibold">
        {{ replacement ? 'Vertretung für ' + replacement.lecturer_name : 'Lehrkraft zuweisen' }}
      </legend>
      <p>
        Die Zuweisung umfasst alle Termine des Auftrags. Verfügbarkeit und Konditionen werden bei Bestätigung
        geprüft.
      </p>
      <label
        >Lehrkraft suchen<Input v-model="search" maxlength="200" @keydown.enter.prevent="emit('lookup')"
      /></label>
      <Button variant="outline" @click="emit('lookup')">Kandidaten laden</Button>
      <template v-if="term === search.trim()">
        <label v-if="people.length">
          Lehrkraft
          <Select v-model="chosen">
            <option value="">Bitte auswählen</option>
            <option v-for="person in people" :key="person.id" :value="person.id">
              {{ person.name }} · {{ eligibility[person.eligibility] || 'Nicht zuweisbar' }}
            </option>
          </Select>
        </label>
        <p v-else-if="!busy">Keine Personen gefunden.</p>
        <template v-if="selected">
          <strong>{{ selected.name }}</strong>
          <p>
            {{ eligibility[selected.eligibility] || 'Nicht zuweisbar' }} · Konditionen
            {{ selected.terms_version }}
          </p>
          <p v-if="selected.quote">
            Gesamt · {{ selected.quote.total_amount.toLocaleString('de-DE', { minimumFractionDigits: 2 }) }}
            {{ selected.quote.currency }}
          </p>
          <p v-if="selected.match_reasons?.length">
            {{
              selected.match_reasons
                .map((tag) => matchReasons[tag])
                .filter(Boolean)
                .join(' · ')
            }}
          </p>
          <label v-if="replacement">
            Wechsel begründen
            <Textarea v-model="reason" minlength="5" maxlength="1000" required />
          </label>
          <Button
            v-if="!replacement && selected.eligibility === 'exception_available'"
            variant="outline"
            role="checkbox"
            class="whitespace-normal"
            :aria-checked="exception"
            @click="exception = !exception"
            >{{ exception ? '✓ ' : '' }}Zwangsweise zuweisen (Vertragsausnahme bestätigen)</Button
          >
        </template>
      </template>
    </fieldset>
    <div class="mt-3 grid gap-2">
      <Button type="submit" :disabled="busy || (!pending && !canSubmit)">{{
        pending ? 'Gleiche Anfrage wiederholen' : replacement ? 'Wechsel bestätigen' : 'Zuweisung bestätigen'
      }}</Button>
      <Button v-if="!pending" variant="outline" :disabled="busy" @click="emit('reset')">Abbrechen</Button>
      <Button v-else variant="outline" :disabled="busy" @click="emit('retry')">Stand neu laden</Button>
    </div>
  </form>
</template>
