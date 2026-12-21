<script setup lang="ts">
import { computed, ref, shallowRef, watch, onScopeDispose } from 'vue'
import { useRuntimeConfig, useRoute } from '#app'
import { ArrowLeft, FileUp, LoaderCircle, RefreshCw } from 'lucide-vue-next'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import FilePicker from '~/components/ui/FilePicker.vue'
import Select from '~/components/ui/Select.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import ExchangeEntry from '~/components/organisms/ExchangeEntry.vue'
import TransferDiagnostic from '~/components/molecules/TransferDiagnostic.vue'
import ExchangeExport from '~/components/templates/ExchangeExport.vue'
import {
  exchangeAccess,
  importReviewed,
  reviewDestination,
  type ExchangeContext,
} from '~/lib/course-exchange'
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

const portal = usePortal()
const { session, permissions } = usePortalAuth()
const route = useRoute()
const config = useRuntimeConfig().public
const access = shallowRef<Access>()
const denied = ref(false)
const opening = ref(false)
const busy = ref<'read' | 'check' | 'import' | ''>('')
const issue = shallowRef<ExchangeDiagnostic>()
const entries = shallowRef<ReviewEntry[]>([])
const matches = shallowRef<Record<string, CourseJsonExistingMatch[]> | null>(null)
const company = ref('')
const actions = ref<Record<string, string>>({})
const copies = ref<Record<string, boolean>>({})
const plan = shallowRef<CourseJsonBatchAttempt[]>([])
const outcomes = shallowRef<Record<string, RowState>>({})
const approved = ref(false)
const showExport = ref(!!(route.query.job || route.query.template || route.query.run))
let scope = new AbortController()
let active: AbortController | undefined
function context(signal = scope.signal): ExchangeContext {
  if (!portal || !session.value) throw new Error('session_changed')
  return {
    client: portal,
    session: session.value,
    permissions: permissions.value,
    signal,
    config,
  }
}
const exportContext = computed(() => (access.value && showExport.value ? context() : undefined))
const review = computed(() =>
  access.value ? localReview(entries.value, access.value, company.value || null) : undefined,
)
const rows = computed(() => (review.value ? matchReview(review.value, matches.value ?? {}) : []))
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
    (access.value?.scope === 'company' && selected.value.some((row) => row.offer)),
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
  return AbortSignal.any([scope.signal, active.signal])
}
async function initialize() {
  scope.abort()
  scope = new AbortController()
  reset()
  access.value = undefined
  denied.value = false
  opening.value = true
  const signal = scope.signal
  try {
    const result = await exchangeAccess(context())
    if (signal.aborted) return
    access.value = result
    const preferred = result.companies.find((c) => c.id === route.query.company)
    company.value = preferred?.id ?? (result.companies.length === 1 ? result.companies[0]!.id : '')
  } catch (error) {
    if (signal.aborted) return
    issue.value = exchangeError(error, 'check')
    denied.value = issue.value.code === '42501'
  } finally {
    if (!signal.aborted) opening.value = false
  }
}
watch(
  () => [session.value?.user.id ?? '', ...permissions.value].sort().join(','),
  () => void initialize(),
  { immediate: true },
)
onScopeDispose(() => {
  active?.abort()
  scope.abort()
})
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
async function inspect(files: File[]) {
  if (locked.value || !access.value) return
  reset()
  const signal = start('read')
  try {
    const result = await inspectInBrowser(files, signal)
    signal.throwIfAborted()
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
    const candidates = access.value.companies.filter((c) => named.has(c.name.trim().toLocaleLowerCase('de')))
    if (!company.value && named.size === 1 && candidates.length === 1) company.value = candidates[0]!.id
  } catch (e) {
    if (!signal.aborted) issue.value = exchangeError(e, 'read')
  } finally {
    if (!signal.aborted) busy.value = ''
  }
  if (entries.value.length && !signal.aborted) await check()
}
async function check() {
  if (!review.value || locked.value || !access.value) return
  const signal = start('check')
  actions.value = {}
  copies.value = {}
  matches.value = null
  approved.value = false
  const snapshot = review.value
  try {
    const result = await reviewDestination(
      context(signal),
      snapshot.groups.flatMap((g) => g.candidates),
    )
    signal.throwIfAborted()
    matches.value = result
    for (const row of matchReview(snapshot, result)) {
      const foreign = access.value.companies.find((c) => c.id === company.value)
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
    if (!signal.aborted) issue.value = exchangeError(e, 'check')
  } finally {
    if (!signal.aborted) busy.value = ''
  }
}
function state(key: string, value: RowState) {
  outcomes.value = { ...outcomes.value, [key]: value }
}
async function apply() {
  if (
    busy.value ||
    !access.value ||
    !matches.value ||
    !review.value ||
    !commitCount.value ||
    (committing.value && !approved.value)
  )
    return
  const signal = start('import')
  const ctx = context(signal)
  const account = access.value.scope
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
      signal.throwIfAborted()
      plan.value = prepared
    }
    const done = plan.value
      .filter((item) => outcomes.value[item.key]?.status === 'imported')
      .map((item) => item.key)
    const pending = plan.value.filter((item) => !done.includes(item.key))
    for (const item of pending) state(item.key, { status: 'pending', requestId: item.requestId })
    await applyCourseJsonBatch(
      pending,
      async (attempt) => {
        signal.throwIfAborted()
        state(attempt.key, { status: 'saving', requestId: attempt.requestId })
        return importReviewed(ctx, account, attempt)
      },
      {
        signal,
        importedKeys: done,
        onOutcome: (outcome) => {
          if (signal.aborted) return
          const requestId = outcomes.value[outcome.key]?.requestId
          state(
            outcome.key,
            outcome.status === 'failed'
              ? {
                  status: 'failed',
                  issue: exchangeError(outcome.error),
                  requestId,
                }
              : { status: 'imported', receipt: outcome.receipt, requestId },
          )
        },
      },
    )
  } catch (e) {
    if (!signal.aborted) issue.value = exchangeError(e)
  } finally {
    if (!signal.aborted) busy.value = ''
  }
}
</script>
<template>
  <div class="mx-auto min-w-0 max-w-6xl space-y-5">
    <header class="flex flex-wrap items-center justify-between gap-3">
      <h2 class="text-2xl font-semibold">Kursdaten übertragen</h2>
      <Button variant="outline" as-child
        ><NuxtLink to="/courses"><ArrowLeft aria-hidden="true" />Kurse</NuxtLink></Button
      >
    </header>
    <AsyncState v-if="opening" state="loading" />
    <AsyncState v-else-if="!access" :state="denied ? 'denied' : 'unavailable'" @retry="initialize" />
    <div v-else class="grid min-w-0 items-start gap-5 lg:grid-cols-[minmax(0,1fr)_20rem]">
      <div class="grid min-w-0 gap-4">
        <Card class="grid min-w-0 gap-4">
          <h2 class="flex items-center gap-2 text-lg font-semibold">
            <FileUp class="size-5 text-primary" aria-hidden="true" />JSON importieren
          </h2>
          <label class="grid min-w-0 gap-1 text-sm"
            >Zielunternehmen
            <Select v-model="company" :disabled="locked">
              <option value="">
                {{ access.scope === 'staff' ? 'Ohne Unternehmen (nur freie Kurse)' : 'Unternehmen wählen' }}
              </option>
              <option v-for="c in access.companies" :key="c.id" :value="c.id">
                {{ c.name }}
              </option>
            </Select>
          </label>
          <FilePicker
            label="Kursdateien auswählen"
            accept=".json,.zip"
            multiple
            :disabled="locked"
            @files="inspect"
          />
          <p class="text-sm text-muted-foreground">
            Bis zu 120 JSON-Dateien oder ZIP-Archive mit insgesamt 128 MiB. Eingebettete PDF-Anhänge werden
            beim JSON-Import übersprungen.
          </p>
          <p v-if="busy" role="status" class="flex items-center gap-2 text-sm">
            <LoaderCircle aria-hidden="true" class="size-4 motion-safe:animate-spin" />{{
              busy === 'read'
                ? 'Dateien werden geprüft …'
                : busy === 'check'
                  ? 'Vorhandene Kurse werden abgeglichen …'
                  : 'Import läuft …'
            }}
          </p>
          <TransferDiagnostic v-if="issue" :issue="issue" />
          <div v-if="entries.length" class="flex flex-wrap items-center justify-between gap-2 border-t pt-3">
            <span class="text-sm font-medium" role="status"
              >{{ entries.length }} {{ entries.length === 1 ? 'Eintrag' : 'Einträge' }} ·
              {{ complete }} importiert · {{ commitCount }} ausgewählt</span
            >
            <Button v-if="!locked" variant="outline" size="sm" @click="check"
              ><RefreshCw aria-hidden="true" />Erneut abgleichen</Button
            >
            <Button v-if="busy === 'read' || busy === 'check'" variant="outline" @click="reset"
              >Abbrechen</Button
            >
          </div>
        </Card>
        <ExchangeEntry
          v-for="row in rows"
          :key="row.key"
          :row="row"
          :state="outcomes[row.key]"
          :staff="access.scope === 'staff'"
          :enabled="review?.inputs.has(row.key) ?? false"
          :reviewed="matches !== null"
          :locked="locked"
          :action="actions[row.key] ?? 'skip'"
          :copy="copies[row.key] ?? false"
          @update:action="actions[row.key] = $event"
          @update:copy="copies[row.key] = $event"
        />
        <Card v-if="entries.length && matches" class="space-y-3">
          <Checkbox v-if="committing && commitCount" v-model="approved" :disabled="!!busy"
            >Ich bestätige die ausgewählten Veröffentlichungen, Anfragen und verbindlichen
            Zuweisungen.</Checkbox
          >
          <div class="flex flex-wrap gap-2">
            <Button v-if="commitCount" :disabled="!!busy || (committing && !approved)" @click="apply">{{
              plan.length
                ? 'Offene Einträge erneut versuchen'
                : commitCount === 1
                  ? '1 Eintrag importieren'
                  : commitCount + ' Einträge importieren'
            }}</Button>
            <Button :disabled="!!busy" variant="outline" @click="reset">Neue Auswahl</Button>
          </div>
        </Card>
      </div>
      <aside v-if="access.scope === 'staff'" class="min-w-0">
        <ExchangeExport v-if="exportContext" :context="exportContext" :offers="access.offers" />
        <Card v-else class="grid gap-3"
          ><h2 class="font-semibold">JSON exportieren</h2>
          <p class="text-sm text-muted-foreground">
            Vorlagen, Durchführungen und Aufträge mit ausgewählten Anhängen herunterladen.
          </p>
          <Button variant="outline" @click="showExport = true">Export öffnen</Button></Card
        >
      </aside>
    </div>
  </div>
</template>
