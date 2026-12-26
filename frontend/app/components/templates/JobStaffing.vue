<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import JobStaffingCandidateForm from '~/components/organisms/JobStaffingCandidateForm.vue'
import JobStaffingOverview from '~/components/organisms/JobStaffingOverview.vue'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useScopedAction } from '~/composables/useScopedAction'
import { meetingHref } from '~/lib/agenda-command'
import { blockLecturerForCompany } from '~/lib/company-roster'
import {
  assign,
  assignmentCommand,
  assignmentRights,
  candidates,
  changeStaffing,
  eligibility,
  inspectStaffing,
  jobBlockingReasons,
  type Booking,
  type Candidate,
  type StaffAction,
} from '~/lib/job-staffing'
import type { JobDetail } from '~/lib/jobs'
import { invalidateDomainQueries } from '~/lib/query-client'
import { zonedInstant } from '../../../shared/courses/dates'

const props = defineProps<{ job: JobDetail }>()
const emit = defineEmits<{ changed: [job: string] }>()
const { permissions } = usePortalAuth()
const open = ref(false)
const { run, data, state, error, retry, busy } = useScopedAction(
  () => (open.value ? props.job.id : undefined),
  (rpc, ctx) => inspectStaffing(rpc, props.job, ctx.session.user.id),
)
const result = computed(() => data.value?.info)
const rights = computed(() => data.value && assignmentRights(data.value.info, props.job, data.value.actor))
const canOfferBlock = computed(
  () =>
    Boolean(result.value?.organisation_id) &&
    (permissions.value.includes('organisations.manage') || permissions.value.includes('jobs.manage')),
)
const contact = computed(() => result.value?.dispatch_contact ?? data.value?.options?.contact)
const meeting = computed(() => meetingHref(result.value?.meeting_url ?? ''))
const classId = ref('')
const reason = ref('')
const reopenDeadline = ref('')
const search = ref('')
const chosen = ref('')
const exception = ref(false)
const blockCompany = ref(false)
const blockNotice = ref('')
const blockTone = ref<'success' | 'info' | 'destructive'>('info')
const loadingCandidates = ref(false)
const submitting = ref(false)
const people = shallowRef<Candidate[]>()
const selected = computed(() => people.value?.find((c) => c.id === chosen.value))
const replacement = shallowRef<Booking>()
const pendingBlock = shallowRef<Booking>()
const operation = shallowRef<StaffAction>()
const pending = shallowRef<ReturnType<typeof assignmentCommand>>()
const refusal = ref('')
const blockingReasons = computed(() =>
  jobBlockingReasons(props.job, result.value, Boolean(replacement.value)),
)

const canSubmit = computed(() =>
  Boolean(
    selected.value &&
    !pending.value &&
    !loadingCandidates.value &&
    (!replacement.value || reason.value.trim().length >= 5) &&
    (selected.value.eligibility === 'eligible' ||
      (!replacement.value && selected.value.eligibility === 'exception_available' && exception.value)),
  ),
)

function reset() {
  operation.value = pending.value = replacement.value = pendingBlock.value = people.value = undefined
  refusal.value = reason.value = reopenDeadline.value = search.value = chosen.value = error.value = ''
  exception.value = false
  blockCompany.value = false
  loadingCandidates.value = false
  submitting.value = false
  classId.value = result.value?.class_id ?? ''
}
watch(data, reset)
watch(chosen, () => {
  exception.value = false
})
function toggle(value: boolean) {
  open.value = value
  if (!value) {
    blockNotice.value = ''
    blockTone.value = 'info'
  }
}
function lookup() {
  const value = search.value.trim()
  if (people.value === undefined) people.value = []
  loadingCandidates.value = true
  error.value = ''
  void run(
    (rpc, current) => candidates(rpc, current, value, replacement.value?.id),
    (rows) => {
      people.value = rows
      if (chosen.value && !rows.some((row) => row.id === chosen.value)) chosen.value = ''
    },
  ).finally(() => {
    loadingCandidates.value = false
  })
}
function start(claim?: Booking) {
  reset()
  replacement.value = claim
  people.value = []
  lookup()
}
function submit() {
  if (!pending.value && !canSubmit.value) return
  submitting.value = true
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
      if (status === 'confirmed') {
        invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
        emit('changed', props.job.id)
      } else {
        reset()
        refusal.value = eligibility[status] ?? 'Zuweisung abgelehnt. Bitte Stand neu laden.'
      }
    },
  ).finally(() => {
    submitting.value = false
  })
}
function confirm() {
  const action = operation.value
  if (!action) return
  let reopenClaimDeadline: string | undefined
  if (action.action === 'cancel' || action.action === 'reopen') {
    const length = reason.value.trim().length
    if (length < 5 || length > 1000) {
      error.value = 'Bitte eine Begründung mit 5 bis 1000 Zeichen eingeben.'
      return
    }
  }
  if (action.action === 'reopen' && reopenDeadline.value.trim()) {
    const iso = zonedInstant(reopenDeadline.value.trim(), props.job.time_zone)
    if (!iso) {
      error.value = `Bitte eine gültige, eindeutige Annahmefrist in der Zeitzone ${props.job.time_zone} eingeben.`
      return
    }
    const deadlineMs = Date.parse(iso)
    if (deadlineMs <= Date.now()) {
      error.value = 'Die neue Annahmefrist muss in der Zukunft liegen.'
      return
    }
    if (props.job.job_sessions.length) {
      const firstStart = Math.min(...props.job.job_sessions.map((slot) => Date.parse(slot.starts_at)))
      if (Number.isFinite(firstStart) && deadlineMs > firstStart) {
        error.value = 'Die neue Annahmefrist darf nicht nach dem ersten Termin liegen.'
        return
      }
    }
    reopenClaimDeadline = iso
  }
  const shouldBlock = action.action === 'cancel' && blockCompany.value
  const orgId = result.value?.organisation_id ?? ''
  const targetClaim =
    action.action === 'cancel' ? result.value?.claims.find((c) => c.id === action.claim) : undefined
  blockNotice.value = ''
  blockTone.value = 'info'
  void run(
    async (rpc, current, key) => {
      const id = await changeStaffing(
        rpc,
        current,
        action.action === 'cancel'
          ? { ...action, why: reason.value }
          : action.action === 'reopen'
            ? {
                ...action,
                why: reason.value,
                ...(reopenClaimDeadline !== undefined ? { claimDeadline: reopenClaimDeadline } : {}),
              }
            : action,
        key,
      )
      let warning = ''
      if (shouldBlock && orgId && targetClaim) {
        try {
          const outcome = await blockLecturerForCompany(
            rpc,
            orgId,
            targetClaim.lecturer_id,
            targetClaim.lecturer_name,
          )
          if (outcome === 'unavailable') {
            warning =
              'Zuweisung wurde entfernt. Die Sperre für weitere Kurse konnte hier nicht gesetzt werden – bitte unter Unternehmen → Dozenten & Sperren prüfen.'
          }
        } catch {
          warning =
            'Zuweisung wurde entfernt. Die Sperre für weitere Kurse konnte hier nicht gesetzt werden – bitte unter Unternehmen → Dozenten & Sperren prüfen.'
        }
      }
      return { id, warning }
    },
    ({ id, warning }) => {
      blockTone.value = 'info'
      blockNotice.value = warning
      invalidateDomainQueries('orders:', 'cq:', 'dashboard', 'agenda', 'course-')
      emit('changed', id)
    },
  )
}
function requestBlock(claim: Booking) {
  operation.value = undefined
  blockNotice.value = ''
  error.value = ''
  pendingBlock.value = claim
}
function confirmBlock() {
  const targetClaim = pendingBlock.value
  const orgId = result.value?.organisation_id ?? ''
  if (!targetClaim || !orgId || !canOfferBlock.value) return
  blockNotice.value = ''
  blockTone.value = 'info'
  void run(
    (rpc) => blockLecturerForCompany(rpc, orgId, targetClaim.lecturer_id, targetClaim.lecturer_name),
    (outcome) => {
      pendingBlock.value = undefined
      if (outcome === 'blocked') {
        blockTone.value = 'success'
        blockNotice.value = `${targetClaim.lecturer_name} wurde für weitere Kurse dieses Unternehmens gesperrt.`
      } else if (outcome === 'already_blocked') {
        blockTone.value = 'info'
        blockNotice.value = `${targetClaim.lecturer_name} war bereits für weitere Kurse dieses Unternehmens gesperrt.`
      } else {
        blockTone.value = 'destructive'
        blockNotice.value =
          'Die Sperre für weitere Kurse konnte hier nicht gesetzt werden – bitte unter Unternehmen → Dozenten & Sperren prüfen.'
      }
    },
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
  <PortalDisclosure
    :open="open"
    :label="job.dispatch_only ? 'Disposition' : 'Zuweisungen und Disposition'"
    class="rounded-lg text-sm [overflow-wrap:anywhere]"
    content-class="space-y-3"
    @toggle="toggle"
  >
    <AsyncState v-if="!data || !result || !rights" :state="state" @retry="retry++" />
    <template v-else>
      <UAlert
        v-if="blockNotice"
        :color="blockTone === 'destructive' ? 'error' : blockTone"
        variant="subtle"
        :role="blockTone === 'destructive' ? 'alert' : 'status'"
        :description="blockNotice"
      />
      <UAlert v-if="refusal" color="error" variant="subtle" role="alert" :description="refusal" />
      <JobStaffingCandidateForm
        v-if="people"
        v-model:search="search"
        v-model:chosen="chosen"
        v-model:reason="reason"
        v-model:exception="exception"
        :replacement="replacement"
        :people="people"
        :selected="selected"
        :blocking-reasons="blockingReasons"
        :loading="loadingCandidates"
        :submitting="submitting"
        :pending="!!pending"
        :can-submit="canSubmit"
        @lookup="lookup"
        @submit="submit"
        @reset="reset"
        @retry="retry++"
      />
      <form v-else-if="pendingBlock" class="grid gap-3" @submit.prevent="confirmBlock">
        <p>Lehrkraft für dieses Unternehmen sperren · {{ pendingBlock.lecturer_name }}</p>
        <p class="text-xs text-muted">
          Die bestehende Zuweisung bleibt erhalten, sofern du sie nicht separat stornierst. Es wird kein
          separater Sperrgrund gespeichert.
        </p>
        <UButton type="submit" color="error" variant="solid" :disabled="busy"
          >Für Unternehmen sperren</UButton
        >
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          :disabled="busy"
          @click="pendingBlock = undefined"
          >Abbrechen</UButton
        >
      </form>
      <form v-else-if="operation" class="grid gap-3" @submit.prevent="confirm">
        <p>{{ operations[operation.action] }} · {{ job.title }}</p>
        <template v-if="operation.action === 'cancel' || operation.action === 'reopen'">
          <p v-if="operation.action === 'cancel'" class="text-xs text-muted">
            Das Entfernen der Lehrkraft gibt zukünftige Termine und Kurschats frei. Dies funktioniert für
            kommende sowie laufende, noch nicht abgerechnete Kurse. Bereits abgerechnete Kurse erfordern zuvor
            eine Finanzprüfung.
          </p>
          <p v-else class="text-xs text-muted">Bitte gib an, warum der Auftrag erneut ausgeschrieben wird.</p>
          <label class="grid gap-1 text-sm">
            {{ operation.action === 'cancel' ? 'Stornierung begründen' : 'Erneute Ausschreibung begründen' }}
            <UTextarea v-model="reason" minlength="5" maxlength="1000" required class="w-full" />
          </label>
          <label v-if="operation.action === 'reopen'" class="grid gap-1 text-sm">
            Neue Annahmefrist (optional, {{ job.time_zone }})
            <UInput v-model="reopenDeadline" type="datetime-local" class="w-full" />
          </label>
          <div v-if="operation.action === 'cancel' && canOfferBlock" class="grid gap-1">
            <UCheckbox
              v-model="blockCompany"
              label="Lehrkraft zusätzlich für weitere Kurse dieses Unternehmens sperren"
            />
            <p class="text-xs text-muted">Es wird kein separater Sperrgrund gespeichert.</p>
          </div>
        </template>
        <p v-if="operation.action === 'dispatch'">
          {{ data.options?.classes.find((item) => item.id === classId)?.name || 'Keine Klasse' }}
        </p>
        <UButton
          type="submit"
          :disabled="
            busy ||
            ((operation.action === 'cancel' || operation.action === 'reopen') &&
              (reason.trim().length < 5 || reason.trim().length > 1000))
          "
          :color="operation.action === 'cancel' ? 'error' : 'primary'"
          variant="solid"
          >{{ operations[operation.action] }}</UButton
        >
        <UButton type="button" color="neutral" variant="outline" :disabled="busy" @click="reset"
          >Abbrechen</UButton
        >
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
        :can-block="canOfferBlock"
        :blocking="busy"
        :blocking-reasons="blockingReasons"
        @start="start"
        @operate="
          (next) => {
            reason = ''
            reopenDeadline = ''
            error = ''
            operation = next
          }
        "
        @block="requestBlock"
        @retry="retry++"
      />
      <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    </template>
  </PortalDisclosure>
</template>
