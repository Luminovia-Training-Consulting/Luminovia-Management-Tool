<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobStaffingCandidateForm from '~/components/organisms/JobStaffingCandidateForm.vue'
import JobStaffingOverview from '~/components/organisms/JobStaffingOverview.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Textarea from '~/components/ui/Textarea.vue'
import { useScopedAction } from '~/composables/useScopedAction'
import { meetingHref } from '~/lib/agenda-command'
import {
  assign,
  assignmentCommand,
  assignmentRights,
  candidates,
  changeStaffing,
  eligibility,
  inspectStaffing,
  type Booking,
  type Candidate,
  type StaffAction,
} from '~/lib/job-staffing'
import type { JobDetail } from '~/lib/jobs'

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
const classId = ref('')
const reason = ref('')
const search = ref('')
const term = ref('')
const chosen = ref('')
const exception = ref(false)
const people = shallowRef<Candidate[]>()
const selected = computed(() => people.value?.find((c) => c.id === chosen.value))
const replacement = shallowRef<Booking>()
const operation = shallowRef<StaffAction>()
const pending = shallowRef<ReturnType<typeof assignmentCommand>>()
const refusal = ref('')

const canSubmit = computed(() =>
  Boolean(
    selected.value &&
    !pending.value &&
    term.value === search.value.trim() &&
    (!replacement.value || reason.value.trim().length >= 5) &&
    (selected.value.eligibility === 'eligible' ||
      (!replacement.value && selected.value.eligibility === 'exception_available' && exception.value)),
  ),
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
function toggle(value: boolean) {
  open.value = value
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
  <Disclosure
    :open="open"
    :label="job.dispatch_only ? 'Disposition' : 'Zuweisungen und Disposition'"
    class="rounded-lg text-sm [overflow-wrap:anywhere]"
    content-class="space-y-3"
    @toggle="toggle"
  >
    <AsyncState v-if="!data || !result || !rights" :state="state" @retry="retry++" />
    <template v-else>
      <Alert v-if="refusal" tone="destructive">{{ refusal }}</Alert>
      <JobStaffingCandidateForm
        v-if="people"
        v-model:search="search"
        v-model:chosen="chosen"
        v-model:reason="reason"
        v-model:exception="exception"
        :replacement="replacement"
        :people="people"
        :selected="selected"
        :term="term"
        :busy="busy"
        :pending="!!pending"
        :can-submit="canSubmit"
        @lookup="lookup"
        @submit="submit"
        @reset="reset"
        @retry="retry++"
      />
      <form v-else-if="operation" class="grid gap-3" @submit.prevent="confirm">
        <p>{{ operations[operation.action] }} · {{ job.title }}</p>
        <label v-if="operation.action === 'cancel'" class="grid gap-1 text-sm">
          Stornierung begründen
          <Textarea v-model="reason" minlength="5" maxlength="1000" required />
        </label>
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
      <JobStaffingOverview
        v-else
        v-model:class-id="classId"
        :job="job"
        :result="result"
        :options="data.options"
        :rights="rights"
        :meeting="meeting"
        :contact="contact"
        @start="start"
        @operate="operation = $event"
        @retry="retry++"
      />
      <Alert v-if="error" tone="destructive">{{ error }}</Alert>
    </template>
  </Disclosure>
</template>
