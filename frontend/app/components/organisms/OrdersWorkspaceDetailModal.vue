<script setup lang="ts">
import { computed } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import OrderActivity from '~/components/organisms/OrderActivity.vue'
import OrderDetails from '~/components/organisms/OrderDetails.vue'
import { jobCustomer, jobMode, jobTime, jobTotal, type JobDetail, type JobError } from '~/lib/jobs'
import type { OrderContext, Withdrawal } from '~/lib/order-inspector'
import type { Allocation, Order, OrderFile } from '~/lib/orders'

const props = defineProps<{
  selected?: Order
  detailError?: JobError
  allocation?: Allocation
  selectedJobDetail?: JobDetail
  selectedCourseRunId: string | null
  activity?: {
    context: OrderContext | undefined
    withdrawal: Withdrawal | undefined
  }
  withdrawalError: boolean
  files?: OrderFile[]
  fileError: boolean
  pending: string
  failed: string
  sickDayNotice: string
  canManageJobs: boolean
  canProposeSubstitution: boolean
  currentUserId?: string
}>()

defineSlots<{
  'allocation-links': (props: { jobId: string }) => unknown
  'allocation-sick-day': (props: { allocation: Allocation }) => unknown
  'allocation-compensation': (props: { allocation: Allocation }) => unknown
  'detail-links': (props: { jobId: string }) => unknown
}>()

const emit = defineEmits<{
  close: []
  retry: []
  download: [file: OrderFile]
  openDirectEdit: [jobId: string, title?: string]
  openPropose: []
  withdraw: [reason: string]
}>()

const modalDescription = computed(() => {
  const detail = props.selectedJobDetail
  if (detail) {
    const firstSession = detail.job_sessions[0]
    const parts = [
      jobCustomer(detail),
      firstSession ? jobTime(detail.time_zone, firstSession.starts_at, firstSession.ends_at) : '',
      jobMode(detail),
    ].filter(Boolean)
    if (parts.length) return parts.join(' · ')
  }
  if (props.selected?.assigned_lecturers?.length) {
    return `Zugewiesen an: ${props.selected.assigned_lecturers.map((person) => person.name).join(', ')}`
  }
  return 'Auftragsdetails, Dateien und Aktivitäten.'
})
</script>

<template>
  <UModal
    :open="!!selected"
    :title="selected?.title ?? 'Auftrag'"
    :description="modalDescription"
    :ui="{ content: 'max-h-[92dvh] w-[min(60rem,calc(100%-2rem))] sm:max-w-none' }"
    @update:open="
      (open) => {
        if (!open) emit('close')
      }
    "
  >
    <template #body>
      <div class="grid gap-4">
        <AsyncState v-if="detailError" :state="detailError" @retry="emit('retry')" />
        <template v-else-if="allocation">
          <OrderDetails
            :allocation="allocation"
            :title="selected?.title"
            :files="files"
            :file-error="fileError"
            :pending="pending"
            :failed="failed"
            @retry="emit('retry')"
            @download="emit('download', $event)"
          />
          <UAlert
            v-if="sickDayNotice"
            color="success"
            variant="subtle"
            role="status"
            :description="sickDayNotice"
          />
          <slot name="allocation-links" :job-id="allocation.job_id" />
          <UButton
            v-if="canManageJobs"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-pencil"
            class="justify-self-start rounded-full"
            @click="emit('openDirectEdit', allocation.job_id, selected?.title)"
          >
            Auftrag bearbeiten
          </UButton>
          <UButton
            v-if="canProposeSubstitution"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-user-plus"
            class="justify-self-start rounded-full"
            @click="emit('openPropose')"
          >
            Vertretung vorschlagen
          </UButton>
          <template v-if="allocation.lecturer_id === currentUserId">
            <UButton
              :to="{ path: '/changes', query: { claim: allocation.id } }"
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-arrow-left-right"
              class="justify-self-start rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
            >
              Änderungen anfragen
            </UButton>
            <slot name="allocation-sick-day" :allocation="allocation" />
          </template>
          <slot
            v-if="allocation.lecturer_id === currentUserId"
            name="allocation-compensation"
            :allocation="allocation"
          />
          <OrderActivity
            v-if="activity"
            :context="activity.context"
            :withdrawal="activity.withdrawal"
            :busy="!!pending"
            :failure="withdrawalError"
            @withdraw="emit('withdraw', $event)"
            @retry="emit('retry')"
          />
          <AsyncState v-else state="loading" />
        </template>
        <template v-else-if="selectedJobDetail">
          <div class="grid gap-2">
            <UBadge color="success" variant="subtle" class="justify-self-start"
              >Besetzt · Bestätigter Auftrag</UBadge
            >
            <p v-if="selected?.assigned_lecturers?.length" class="text-sm text-muted">
              Zugewiesen an:
              <span class="font-medium text-default">
                {{ selected.assigned_lecturers.map((person) => person.name).join(', ') }}
              </span>
            </p>
            <p v-if="jobCustomer(selectedJobDetail)" class="text-sm text-muted">
              Unternehmen: {{ jobCustomer(selectedJobDetail) }}
            </p>
            <p class="text-sm text-muted">
              Durchführung: {{ jobMode(selectedJobDetail) }}
              <template v-if="selectedJobDetail.location"> · {{ selectedJobDetail.location }}</template>
            </p>
            <p v-if="jobTotal(selectedJobDetail)" class="text-lg font-semibold tabular-nums">
              {{ jobTotal(selectedJobDetail) }}
            </p>
          </div>
          <section v-if="selectedJobDetail.job_sessions.length" class="space-y-2">
            <h3 class="font-semibold">Auftragstermine</h3>
            <p class="text-xs text-muted">Zeitzone · {{ selectedJobDetail.time_zone }}</p>
            <ol class="border-s ps-4">
              <li
                v-for="slot in selectedJobDetail.job_sessions"
                :key="slot.id"
                class="list-disc py-1.5 text-sm marker:text-primary"
              >
                {{ jobTime(selectedJobDetail.time_zone, slot.starts_at, slot.ends_at) }}
              </li>
            </ol>
          </section>
          <slot name="detail-links" :job-id="selectedJobDetail.id" />
          <div class="flex flex-wrap gap-2">
            <UButton
              v-if="canManageJobs"
              color="neutral"
              variant="outline"
              size="sm"
              icon="i-lucide-pencil"
              class="rounded-full"
              @click="emit('openDirectEdit', selectedJobDetail.id, selectedJobDetail.title)"
            >
              Auftrag bearbeiten
            </UButton>
            <UButton
              :to="{ path: '/job-board', query: { job: selectedJobDetail.id } }"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
            >
              Im Auftragsboard verwalten
            </UButton>
            <UButton
              v-if="selectedCourseRunId"
              :to="{ path: '/courses', query: { run: selectedCourseRunId, view: 'course' } }"
              color="neutral"
              variant="outline"
              size="sm"
              class="rounded-full"
            >
              Zum Kurs
            </UButton>
          </div>
        </template>
        <AsyncState v-else state="loading" />
      </div>
    </template>
  </UModal>
</template>
