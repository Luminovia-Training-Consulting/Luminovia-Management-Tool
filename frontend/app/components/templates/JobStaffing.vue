<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { useScopedAction } from '~/composables/useScopedAction'
import {
  inspectStaffing,
  candidates,
  assign,
  assignmentCommand,
  assignmentRights,
  changeStaffing,
  eligibility,
  matchReasons,
  type Candidate,
  type Booking,
  type StaffAction,
} from '~/lib/job-staffing'
import { meetingHref } from '~/lib/agenda-command'
import { jobTime, type JobDetail } from '~/lib/jobs'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Textarea from '~/components/ui/Textarea.vue'
const props = defineProps<{ job: JobDetail }>()
const emit = defineEmits<{ changed: [job: string] }>()
const open = ref(false)
const { run, data, state, error, retry, busy } = useScopedAction(
  () => (open.value ? props.job.id : undefined),
  (rpc, ctx) => inspectStaffing(rpc, props.job, ctx.session.user.id),
)
const result = computed(() => data.value?.info)
const rights = computed(() => data.value && assignmentRights(data.value.info, props.job, data.value.actor))
const contact = computed(() => result.value?.dispatch_contact ?? data.value?.options?.contact)
const meeting = computed(() => meetingHref(result.value?.meeting_url ?? ''))
const classId = ref(''),
  reason = ref(''),
  search = ref(''),
  term = ref(''),
  chosen = ref(''),
  exception = ref(false)
const people = shallowRef<Candidate[]>()
const selected = computed(() => people.value?.find((c) => c.id === chosen.value))
const replacement = ref<Booking>()
const operation = ref<StaffAction>()
const pending = shallowRef<ReturnType<typeof assignmentCommand>>()
const refusal = ref('')
const canSubmit = computed(
  () =>
    selected.value &&
    !pending.value &&
    term.value === search.value.trim() &&
    (!replacement.value || reason.value.trim().length >= 5) &&
    (selected.value.eligibility === 'eligible' ||
      (!replacement.value && selected.value.eligibility === 'exception_available' && exception.value)),
)
function reset() {
  operation.value = pending.value = replacement.value = people.value = undefined
  refusal.value = reason.value = search.value = term.value = chosen.value = error.value = ''
  exception.value = false
  classId.value = result.value?.class_id ?? ''
}
watch(data, reset)
watch(chosen, () => {
  exception.value = false
})
function toggle(e: Event) {
  open.value = (e.currentTarget as HTMLDetailsElement).open
}
function lookup() {
  const value = search.value.trim()
  chosen.value = ''
  people.value = []
  void run(
    (rpc, current) => candidates(rpc, current, value, replacement.value?.id),
    (rows) => {
      term.value = value
      people.value = rows
    },
  )
}
function start(claim?: Booking) {
  reset()
  replacement.value = claim
  lookup()
}
function submit() {
  if (!pending.value && !canSubmit.value) return
  void run(
    async (rpc, current, key) => {
      pending.value ??= assignmentCommand(
        current,
        {
          people: people.value ?? [],
          chosen: chosen.value,
          replace: replacement.value?.id,
          reason: reason.value,
          exception: exception.value,
        },
        key,
      )
      return assign(rpc, pending.value)
    },
    (status) => {
      if (status === 'confirmed') emit('changed', props.job.id)
      else {
        reset()
        refusal.value = eligibility[status] ?? 'Zuweisung abgelehnt. Bitte Stand neu laden.'
      }
    },
  )
}
function confirm() {
  const action = operation.value
  if (!action) return
  void run(
    (rpc, current, key) =>
      changeStaffing(
        rpc,
        current,
        action.action === 'cancel' ? { ...action, why: reason.value } : action,
        key,
      ),
    (id) => emit('changed', id),
  )
}
const operations = {
  cancel: 'Zuweisung stornieren',
  reopen: 'Erneut ausschreiben',
  duplicate: 'Angebot duplizieren',
  dispatch: 'Klasse ändern',
}
</script>
<template>
  <details class="space-y-3 rounded-lg border p-3 text-sm [overflow-wrap:anywhere]" @toggle="toggle">
    <summary class="cursor-pointer font-medium">
      {{ job.dispatch_only ? 'Disposition' : 'Zuweisungen und Disposition' }}
    </summary>
    <AsyncState v-if="!data || !result || !rights" :state="state" @retry="retry++" />
    <template v-else>
      <p v-if="refusal" role="alert">{{ refusal }}</p>
      <form v-if="people" @submit.prevent="submit">
        <fieldset :disabled="busy || !!pending" class="grid min-w-0 gap-3">
          <legend class="mb-2 font-semibold">
            {{ replacement ? 'Vertretung für ' + replacement.lecturer_name : 'Lehrkraft zuweisen' }}
          </legend>
          <p>
            Die Zuweisung umfasst alle Termine des Auftrags. Verfügbarkeit und Konditionen werden bei
            Bestätigung geprüft.
          </p>
          <label
            >Lehrkraft suchen<Input v-model="search" maxlength="200" @keydown.enter.prevent="lookup"
          /></label>
          <Button variant="outline" @click="lookup">Kandidaten laden</Button>
          <template v-if="term === search.trim()">
            <label v-if="people.length"
              >Lehrkraft<Select v-model="chosen"
                ><option value="">Bitte auswählen</option>
                <option v-for="person in people" :key="person.id" :value="person.id">
                  {{ person.name }} · {{ eligibility[person.eligibility] || 'Nicht zuweisbar' }}
                </option></Select
              ></label
            >
            <p v-else-if="!busy">Keine Personen gefunden.</p>
            <template v-if="selected">
              <strong>{{ selected.name }}</strong>
              <p>
                {{ eligibility[selected.eligibility] || 'Nicht zuweisbar' }} · Konditionen
                {{ selected.terms_version }}
              </p>
              <p v-if="selected.quote">
                Gesamt ·
                {{ selected.quote.total_amount.toLocaleString('de-DE', { minimumFractionDigits: 2 }) }}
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
              <label v-if="replacement"
                >Wechsel begründen<Textarea v-model="reason" minlength="5" maxlength="1000" required
              /></label>
              <Button
                v-if="!replacement && selected.eligibility === 'exception_available'"
                variant="outline"
                role="checkbox"
                class="whitespace-normal"
                :aria-checked="exception"
                @click="exception = !exception"
                >{{ exception ? '✓ ' : '' }}Vertragsausnahme für diesen Auftrag bestätigen</Button
              >
            </template></template
          >
        </fieldset>
        <div class="mt-3 grid gap-2">
          <Button type="submit" :disabled="busy || (!pending && !canSubmit)">{{
            pending
              ? 'Gleiche Anfrage wiederholen'
              : replacement
                ? 'Wechsel bestätigen'
                : 'Zuweisung bestätigen'
          }}</Button>
          <Button v-if="!pending" variant="outline" :disabled="busy" @click="reset">Abbrechen</Button>
          <Button v-else variant="outline" :disabled="busy" @click="retry++">Stand neu laden</Button>
        </div>
      </form>
      <form v-else-if="operation" class="grid gap-3" @submit.prevent="confirm">
        <p>{{ operations[operation.action] }} · {{ job.title }}</p>
        <label v-if="operation.action === 'cancel'"
          >Stornierung begründen<Textarea v-model="reason" minlength="5" maxlength="1000" required
        /></label>
        <p v-if="operation.action === 'dispatch'">
          {{ data.options?.classes.find((item) => item.id === classId)?.name || 'Keine Klasse' }}
        </p>
        <Button
          type="submit"
          :disabled="busy || (operation.action === 'cancel' && reason.trim().length < 5)"
          :variant="operation.action === 'cancel' ? 'destructive' : 'default'"
          >{{ operations[operation.action] }}</Button
        >
        <Button variant="outline" :disabled="busy" @click="reset">Abbrechen</Button>
      </form>
      <div v-else class="grid min-w-0 gap-3">
        <p v-if="result.class_name">{{ result.class_name }}</p>
        <a
          v-if="meeting"
          :href="meeting"
          rel="noopener noreferrer"
          target="_blank"
          class="text-primary underline"
          >Besprechung öffnen</a
        >
        <address v-if="contact" class="not-italic">
          <strong>{{ contact.name }}</strong>
          <p>{{ contact.email }}</p>
          <p>{{ contact.phone }}</p>
        </address>
        <template v-if="data.options && rights.dispatch">
          <label
            >Klasse<Select v-model="classId"
              ><option value="">Keine Klasse</option>
              <option v-for="row in data.options.classes" :key="row.id" :value="row.id">
                {{ row.name }}
              </option></Select
            ></label
          >
          <Button
            :disabled="classId === (result.class_id ?? '')"
            variant="outline"
            @click="operation = { action: 'dispatch', classId }"
            >Klasse prüfen</Button
          >
        </template>
        <template v-if="!job.dispatch_only">
          <Button v-if="rights.assign" @click="start()">Lehrkraft zuweisen</Button>
          <Button v-if="rights.reopen" variant="outline" @click="operation = { action: 'reopen' }"
            >Erneut ausschreiben</Button
          >
          <Button v-if="rights.duplicate" variant="outline" @click="operation = { action: 'duplicate' }"
            >Angebot duplizieren</Button
          >
          <Button v-if="result.can_manage" variant="link" as-child
            ><RouterLink :to="{ path: '/changes', query: { job: job.id } }"
              >Änderungen ansehen</RouterLink
            ></Button
          >
          <p v-if="!result.claims.length">Keine Zuweisungen.</p>
          <section v-for="claim in result.claims" :key="claim.id" class="space-y-2 border-t pt-2">
            <strong>{{ claim.lecturer_name }}</strong>
            <p>
              {{ claim.status === 'confirmed' ? 'Bestätigt' : 'Storniert' }} ·
              {{ jobTime(job.time_zone, claim.created_at) }}
            </p>
            <p v-for="(event, i) in claim.events?.filter((e) => e.reason)" :key="i">
              {{ jobTime(job.time_zone, event.created_at) }} · {{ event.reason }}
            </p>
            <Button v-if="rights.replace(claim)" size="sm" variant="outline" @click="start(claim)"
              >Lehrkraft wechseln</Button
            >
            <Button
              v-if="rights.cancel(claim)"
              size="sm"
              variant="outline"
              @click="operation = { action: 'cancel', claim: claim.id, why: '' }"
              >Zuweisung stornieren</Button
            >
          </section>
        </template>
        <Button
          v-if="
            !result.claims.length &&
            job.dispatch_only &&
            !data.options &&
            !meeting &&
            !contact &&
            !result.class_name
          "
          variant="outline"
          @click="retry++"
          >Keine Daten · Aktualisieren</Button
        >
      </div>
      <p v-if="error" role="alert">{{ error }}</p>
    </template>
  </details>
</template>
