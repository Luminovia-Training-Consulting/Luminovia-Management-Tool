<script setup lang="ts">
import type { CourseJsonExistingMatch } from '../../../shared/courses/course-json-batch-existing'
import type { ReviewRow, RowState } from '~/lib/exchange-review'
import ExchangeEntry from '~/components/organisms/ExchangeEntry.vue'
import ExchangeCommitCard from '~/components/molecules/ExchangeCommitCard.vue'

defineProps<{
  rows: ReviewRow[]
  outcomes: Record<string, RowState>
  staff: boolean
  enabledKeys: Set<string>
  matches: Record<string, CourseJsonExistingMatch[]> | null
  locked: boolean
  actions: Record<string, string>
  copies: Record<string, boolean>
  showCommit: boolean
  committing: boolean
  commitCount: number
  busy: boolean
  hasPlan: boolean
}>()

const approved = defineModel<boolean>('approved', { required: true })

defineEmits<{
  updateAction: [key: string, value: string]
  updateCopy: [key: string, value: boolean]
  apply: []
  reset: []
}>()
</script>

<template>
  <ExchangeEntry
    v-for="row in rows"
    :key="row.key"
    :row="row"
    :state="outcomes[row.key]"
    :staff="staff"
    :enabled="enabledKeys.has(row.key)"
    :reviewed="matches !== null"
    :locked="locked"
    :action="actions[row.key] ?? 'skip'"
    :copy="copies[row.key] ?? false"
    @update:action="$emit('updateAction', row.key, $event)"
    @update:copy="$emit('updateCopy', row.key, $event)"
  />
  <ExchangeCommitCard
    v-if="showCommit"
    v-model:approved="approved"
    :committing="committing"
    :commit-count="commitCount"
    :busy="busy"
    :has-plan="hasPlan"
    @apply="$emit('apply')"
    @reset="$emit('reset')"
  />
</template>
