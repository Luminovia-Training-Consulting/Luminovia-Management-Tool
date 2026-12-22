<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import ExchangeReviewSection from '~/components/organisms/ExchangeReviewSection.vue'
const ExchangeImportCard = defineAsyncComponent(() => import('~/components/organisms/ExchangeImportCard.vue'))
import { useCourseExchangeImport } from '~/composables/courses/useCourseExchangeImport'
import type { ExchangeContext } from '~/lib/course-exchange'
import type { Access } from '~/lib/exchange-review'

const props = defineProps<{
  access: Access
  initialCompany: string
  makeContext: (signal?: AbortSignal) => ExchangeContext
}>()

const {
  busy,
  issue,
  entries,
  matches,
  company,
  actions,
  copies,
  plan,
  outcomes,
  approved,
  enabledKeys,
  rows,
  locked,
  complete,
  commitCount,
  committing,
  reset,
  inspect,
  check,
  apply,
} = useCourseExchangeImport({
  access: computed(() => props.access),
  initialCompany: computed(() => props.initialCompany),
  makeContext: (signal) => props.makeContext(signal),
})
</script>

<template>
  <div class="grid min-w-0 gap-4">
    <ExchangeImportCard
      v-model:company="company"
      :access="access"
      :locked="locked"
      :busy="busy"
      :issue="issue"
      :entry-count="entries.length"
      :complete="complete"
      :commit-count="commitCount"
      @files="inspect"
      @check="check"
      @reset="reset"
    />
    <ExchangeReviewSection
      v-model:approved="approved"
      :rows="rows"
      :outcomes="outcomes"
      :staff="access.scope === 'staff'"
      :enabled-keys="enabledKeys"
      :matches="matches"
      :locked="locked"
      :actions="actions"
      :copies="copies"
      :show-commit="Boolean(entries.length && matches)"
      :committing="committing"
      :commit-count="commitCount"
      :busy="!!busy"
      :has-plan="plan.length > 0"
      @update-action="(key, value) => (actions[key] = value)"
      @update-copy="(key, value) => (copies[key] = value)"
      @apply="apply"
      @reset="reset"
    />
  </div>
</template>
