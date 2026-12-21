<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import ExchangeImportCard from '~/components/organisms/ExchangeImportCard.vue'
import ExchangeReviewSection from '~/components/organisms/ExchangeReviewSection.vue'
import { importReviewed, reviewDestination, type ExchangeContext } from '~/lib/course-exchange'
import { inspectInBrowser } from '~/lib/exchange-reader'
import type { ReviewEntry } from '~/lib/exchange-inspect'
import { exchangeError, type ExchangeDiagnostic } from '~/lib/exchange-errors'
import { localReview, matchReview, reviewedAction, type Access, type RowState } from '~/lib/exchange-review'
import {
  createCourseJsonBatchPlan,
  applyCourseJsonBatch,
  type CourseJsonBatchAttempt,
} from '../../../shared/courses/course-json-batch'
import type { CourseJsonExistingMatch } from '../../../shared/courses/course-json-batch-existing'

const props = defineProps<{
  access: Access
  initialCompany: string
  makeContext: (signal?: AbortSignal) => ExchangeContext
}>()

const busy = ref<'read' | 'check' | 'import' | ''>('')
const issue = shallowRef<ExchangeDiagnostic>()
const entries = shallowRef<ReviewEntry[]>([])
const matches = shallowRef<Record<string, CourseJsonExistingMatch[]> | null>(null)
const company = ref(props.initialCompany)
const actions = ref<Record<string, string>>({})
const copies = ref<Record<string, boolean>>({})
const plan = shallowRef<CourseJsonBatchAttempt[]>([])
const outcomes = shallowRef<Record<string, RowState>>({})
const approved = ref(false)
let active: AbortController | undefined

const review = computed(() => localReview(entries.value, props.access, company.value || null))
const enabledKeys = computed(() => new Set(review.value.inputs.keys()))
const rows = computed(() => matchReview(review.value, matches.value ?? {}))
const locked = computed(() => !!busy.value || plan.value.length > 0)
const complete = computed(
  () => Object.values(outcomes.value).filter((item) => item.status === 'imported').length,
)
const selected = computed(() =>
  rows.value.filter(
    (row) =>
      actions.value[row.key] &&
      actions.value[row.key] !== 'skip' &&
      ((!row.matches.length && !row.parallel) || copies.value[row.key]),
  ),
)
const commitCount = computed(() =>
  plan.value.length ? plan.value.length - complete.value : selected.value.length,
)
const committing = computed(
  () =>
    selected.value.some((row) => actions.value[row.key] !== 'draft') ||
    (props.access.scope === 'company' && selected.value.some((row) => row.offer)),
)

function reset() {
  active?.abort()
  entries.value = []
  matches.value = null
  actions.value = {}
  copies.value = {}
  outcomes.value = {}
  plan.value = []
  approved.value = false
  issue.value = undefined
  busy.value = ''
}

function start(name: 'check' | 'read' | 'import') {
  active?.abort()
  active = new AbortController()
  issue.value = undefined
  busy.value = name
  return active.signal
}

watch(
  () => props.access,
  () => {
    reset()
    company.value = props.initialCompany
  },
)
watch(
  [actions, copies],
  () => {
    approved.value = false
  },
  { deep: true },
)
watch(company, () => {
  if (entries.value.length && !locked.value) void check()
})
onScopeDispose(() => {
  active?.abort()
})

async function inspect(files: File[]) {
  if (locked.value) return
  reset()
  const signal = start('read')
  const ctx = props.makeContext(signal)
  try {
    const result = await inspectInBrowser(files, ctx.signal)
    ctx.signal.throwIfAborted()
    if ('failure' in result) {
      issue.value = result.failure
      return
    }
    entries.value = result.entries
    // Only preselect an unambiguous exact match. Always show it before saving.
    const named = new Set(
      result.entries.flatMap((r) =>
        r.status === 'ready' && r.packageData.organisation_name
          ? [r.packageData.organisation_name.trim().toLocaleLowerCase('de')]
          : [],
      ),
    )
    const candidates = props.access.companies.filter((c) =>
      named.has(c.name.trim().toLocaleLowerCase('de')),
    )
    if (!company.value && named.size === 1 && candidates.length === 1) company.value = candidates[0]!.id
  } catch (e) {
    if (!ctx.signal.aborted) issue.value = exchangeError(e, 'read')
  } finally {
    if (!ctx.signal.aborted) busy.value = ''
  }
  if (entries.value.length && !ctx.signal.aborted) await check()
}

async function check() {
  if (locked.value) return
  const signal = start('check')
  const ctx = props.makeContext(signal)
  actions.value = {}
  copies.value = {}
  matches.value = null
  approved.value = false
  const snapshot = review.value
  try {
    const result = await reviewDestination(
      ctx,
      snapshot.groups.flatMap((g) => g.candidates),
    )
    ctx.signal.throwIfAborted()
    matches.value = result
    for (const row of matchReview(snapshot, result)) {
      const foreign = props.access.companies.find((c) => c.id === company.value)
      const source = snapshot.inputs.get(row.key)?.packageData.organisation_name
      const uncertain = !!(
        source &&
        foreign &&
        source.trim().toLowerCase() !== foreign.name.trim().toLowerCase()
      )
      actions.value[row.key] =
        !snapshot.inputs.has(row.key) ||
        row.requiredAssignment ||
        row.parallel ||
        row.matches.length ||
        uncertain
          ? 'skip'
          : 'draft'
      copies.value[row.key] = false
    }
  } catch (e) {
    if (!ctx.signal.aborted) issue.value = exchangeError(e, 'check')
  } finally {
    if (!ctx.signal.aborted) busy.value = ''
  }
}

function setOutcome(key: string, value: RowState) {
  outcomes.value = { ...outcomes.value, [key]: value }
}

async function apply() {
  if (busy.value || !matches.value || !commitCount.value || (committing.value && !approved.value)) return
  const signal = start('import')
  const ctx = props.makeContext(signal)
  const account = props.access.scope
  const checked = review.value.inputs
  try {
    if (!plan.value.length) {
      const selections = selected.value.map((row) => {
        const source = checked.get(row.key)
        const action = actions.value[row.key]
        if (!source || (action !== 'draft' && action !== 'publish' && action !== 'assign'))
          throw new Error('course_json_batch_destination')
        return reviewedAction(row, source, company.value || null, account, action, !!copies.value[row.key])
      })
      const prepared = await createCourseJsonBatchPlan(selections, ctx.session.user.id, account)
      ctx.signal.throwIfAborted()
      plan.value = prepared
    }
    const done = plan.value
      .filter((item) => outcomes.value[item.key]?.status === 'imported')
      .map((item) => item.key)
    const pending = plan.value.filter((item) => !done.includes(item.key))
    for (const item of pending) setOutcome(item.key, { status: 'pending', requestId: item.requestId })
    await applyCourseJsonBatch(
      pending,
      async (attempt) => {
        ctx.signal.throwIfAborted()
        setOutcome(attempt.key, { status: 'saving', requestId: attempt.requestId })
        return importReviewed(ctx, account, attempt)
      },
      {
        signal: ctx.signal,
        importedKeys: done,
        onOutcome: (outcome) => {
          if (ctx.signal.aborted) return
          const requestId = outcomes.value[outcome.key]?.requestId
          setOutcome(
            outcome.key,
            outcome.status === 'failed'
              ? { status: 'failed', issue: exchangeError(outcome.error), requestId }
              : { status: 'imported', receipt: outcome.receipt, requestId },
          )
        },
      },
    )
  } catch (e) {
    if (!ctx.signal.aborted) issue.value = exchangeError(e)
  } finally {
    if (!ctx.signal.aborted) busy.value = ''
  }
}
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
