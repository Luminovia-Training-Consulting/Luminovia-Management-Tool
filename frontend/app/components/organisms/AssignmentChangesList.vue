<script setup lang="ts">
import { RouterLink } from 'vue-router'
import { assignmentStatusColor, pendingAssignmentAction } from '~/composables/changes/useAssignmentChanges'
import {
  allowedDecisions,
  changeStatus,
  releaseStatus,
  type AssignmentChange,
  type fetchCases,
  type fetchWithdrawals,
} from '~/lib/assignment-changes'
import { shortInstant } from '~/lib/review-command'
import { portalCardClass } from '~/lib/tones'

type CaseItem = Awaited<ReturnType<typeof fetchCases>>['items'][number]
type WithdrawalItem = Awaited<ReturnType<typeof fetchWithdrawals>>['items'][number]

defineProps<{
  releases: boolean
  history: boolean
  manage: boolean
  canOpenOrders: boolean
  busy: boolean
  cases: readonly CaseItem[]
  withdrawals: readonly WithdrawalItem[]
  caseDetails: ReadonlyMap<string, AssignmentChange>
  selectedCaseIds: ReadonlySet<string>
  selectedWithdrawalIds: ReadonlySet<string>
  needsMyDecision: (rowId: string) => boolean
}>()

const emit = defineEmits<{
  shiftPointerdown: [shiftKey: boolean]
  toggleSelect: [id: string]
  decide: [action: 'approve' | 'reject', detail: AssignmentChange]
}>()
</script>

<template>
  <div v-if="releases" class="grid gap-3" @pointerdown.capture="emit('shiftPointerdown', $event.shiftKey)">
    <UCard
      v-for="w in withdrawals"
      :key="w.id"
      :class="portalCardClass({ accent: 'peach' })"
      :ui="{ body: 'flex flex-wrap items-center justify-between gap-3' }"
    >
      <div class="flex min-w-0 items-start gap-2.5">
        <UCheckbox
          :model-value="selectedWithdrawalIds.has(w.id)"
          :disabled="busy"
          :aria-label="`Rücktritt auswählen: ${w.job_title}`"
          class="mt-0.5 min-h-6 gap-0"
          @update:model-value="emit('toggleSelect', w.id)"
        />
        <div class="min-w-0 wrap-anywhere">
          <UBadge color="primary" variant="subtle">{{ releaseStatus[w.status] }}</UBadge>
          <h3 class="mt-2 font-semibold">{{ w.job_title }}</h3>
          <p class="text-sm text-muted">{{ w.lecturer_name }} · {{ shortInstant(w.created_at) }}</p>
        </div>
      </div>
      <UButton
        v-if="(w.can_review && manage) || canOpenOrders"
        color="neutral"
        variant="outline"
        class="rounded-full"
        :to="
          w.can_review && manage
            ? { path: '/job-board', query: { job: w.job_id, withdrawal: w.id } }
            : { path: '/orders', query: { job: w.job_id } }
        "
      >
        Auftrag öffnen
      </UButton>
    </UCard>
  </div>
  <UCard
    v-else
    :class="[portalCardClass({ accent: 'yellow' }), 'overflow-hidden']"
    :ui="{ body: 'divide-y divide-hairline/80 p-0 sm:p-0' }"
    @pointerdown.capture="emit('shiftPointerdown', $event.shiftKey)"
  >
    <div
      v-for="row in cases"
      :key="row.id"
      class="list-row-virtual flex flex-wrap items-start gap-3 px-5 py-4 transition-colors hover:bg-surface-muted/60"
    >
      <UCheckbox
        :model-value="selectedCaseIds.has(row.id)"
        :disabled="busy"
        :aria-label="`Änderung auswählen: ${row.original.title}`"
        class="mt-0.5 min-h-6 shrink-0 gap-0"
        @update:model-value="emit('toggleSelect', row.id)"
      />
      <RouterLink :to="'/changes/' + row.id" class="grid min-w-0 flex-1 gap-1 wrap-anywhere">
        <div class="flex flex-wrap items-center gap-2">
          <UBadge :color="assignmentStatusColor(row.status)" variant="subtle">{{
            changeStatus[row.status]
          }}</UBadge>
          <UBadge v-if="row.proposed.cancel" color="error" variant="subtle">Stornierung</UBadge>
          <UBadge v-if="row.awaiting_coordination" color="neutral" variant="outline">Abstimmung offen</UBadge>
          <UBadge v-if="!history && needsMyDecision(row.id)" color="info" variant="subtle">
            Entscheidung offen
          </UBadge>
          <span class="text-sm text-muted tabular-nums">{{
            shortInstant(row.created_at, row.original.time_zone)
          }}</span>
        </div>
        <strong>{{ row.original.title }}</strong>
        <p v-if="row.lecturer_name" class="text-sm text-muted">{{ row.lecturer_name }}</p>
        <p class="line-clamp-2 text-sm">{{ row.reason }}</p>
      </RouterLink>
      <div
        v-if="!history && caseDetails.get(row.id) && needsMyDecision(row.id)"
        class="flex shrink-0 flex-wrap items-center gap-1.5"
      >
        <UButton
          v-if="pendingAssignmentAction(caseDetails.get(row.id))"
          size="sm"
          color="primary"
          variant="soft"
          class="rounded-full ring-1 ring-inset ring-primary/25"
          :disabled="busy"
          @click="emit('decide', 'approve', caseDetails.get(row.id)!)"
        >
          {{
            pendingAssignmentAction(caseDetails.get(row.id)) === 'approve'
              ? 'Genehmigen'
              : pendingAssignmentAction(caseDetails.get(row.id)) === 'coordinate'
                ? 'Abstimmen'
                : 'Zustimmen'
          }}
        </UButton>
        <UButton
          v-if="allowedDecisions(caseDetails.get(row.id)!).includes('reject')"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full text-danger hover:bg-danger/10"
          :disabled="busy"
          @click="emit('decide', 'reject', caseDetails.get(row.id)!)"
        >
          Ablehnen
        </UButton>
      </div>
    </div>
  </UCard>
</template>
