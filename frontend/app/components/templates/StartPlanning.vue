<script setup lang="ts">
import { UCard } from '#components'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import type { AdminContext } from '~/lib/admin'
import { courseStarts, setStart, type StartPlan } from '~/lib/control'
import { checkLabels } from '~/lib/course-readiness'
import { downloadCsv } from '~/lib/csv-export'
import { invalidateDomainQueries } from '~/lib/query-client'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import ExportButton from '~/components/atoms/ExportButton.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { abortSignalAny } from '~/lib/abort-signal'
const props = withDefaults(defineProps<{ ctx: AdminContext; embedded?: boolean; refreshTick?: number }>(), {
  embedded: false,
  refreshTick: 0,
})
const emit = defineEmits<{ loaded: [count: number] }>()
let activeController: AbortController | undefined
onScopeDispose(() => activeController?.abort())
const plan = shallowRef<StartPlan>()
const busy = ref(false),
  error = ref(false),
  saveError = ref(''),
  run = ref(''),
  owner = ref(''),
  backup = ref(''),
  search = ref(''),
  statusFilter = ref<'all' | keyof typeof statuses>('all')
const statuses = {
  ready: 'Startklar',
  pending: 'In Vorbereitung',
  overdue: 'Überfällig',
  unscheduled: 'Ohne Termin',
}
function statusColor(status: keyof typeof statuses) {
  if (status === 'ready') return 'success'
  if (status === 'overdue') return 'error'
  if (status === 'pending') return 'warning'
  return 'neutral'
}
const statusFilterItems = computed(() => [
  selectItem(`Alle Status (${plan.value?.items.length ?? 0})`, 'all'),
  ...Object.entries(statuses).map(([key, label]) => selectItem(label, key)),
])
const ownerItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...(plan.value?.staff ?? []).map((person) => selectItem(person.name, person.id)),
])
const backupItems = computed(() => [
  selectItem('Keine', ''),
  ...(plan.value?.staff ?? []).map((person) => selectItem(person.name, person.id, owner.value === person.id)),
])
function onStatusFilterChange(value: unknown) {
  const next = fromSelectValue(value)
  if (next === 'all' || next in statuses) statusFilter.value = next as 'all' | keyof typeof statuses
}
const filteredItems = computed(() => {
  const list = plan.value?.items ?? []
  const term = search.value.trim().toLocaleLowerCase('de')
  return list.filter((course) => {
    if (statusFilter.value !== 'all' && course.status !== statusFilter.value) return false
    if (!term) return true
    return [course.title, course.responsible ?? '', course.backup ?? ''].some((text) =>
      text.toLocaleLowerCase('de').includes(term),
    )
  })
})
function exportStartsCsv() {
  if (!filteredItems.value.length) return
  downloadCsv(
    'luminovia-kursstarts.csv',
    ['Kurs', 'Status', 'Start', 'Frist', 'Verantwortlich', 'Vertretung', 'Offene Prüfpunkte'],
    filteredItems.value.map((course) => [
      course.title,
      statuses[course.status],
      course.starts_at ? dateTime(course.starts_at, 'de', course.time_zone) : '',
      course.deadline ? dateTime(course.deadline, 'de', course.time_zone) : '',
      course.responsible ?? 'Management (Team)',
      course.backup ?? '',
      course.missing.map((item) => checkLabels[item]).join(', '),
    ]),
  )
}
function edit(course: StartPlan['items'][number]) {
  saveError.value = ''
  run.value = course.id
  owner.value = course.responsible_id ?? ''
  backup.value = course.backup_id ?? ''
}
async function load(save = false) {
  if (save && busy.value) return
  activeController?.abort()
  const controller = new AbortController()
  activeController = controller
  const ctx = { ...props.ctx, signal: abortSignalAny([controller.signal, props.ctx.signal]) }
  busy.value = true
  error.value = false
  saveError.value = ''
  let saved = false
  try {
    if (save && plan.value) {
      await setStart(ctx, plan.value, run.value, owner.value, backup.value)
      saved = true
      invalidateDomainQueries('course-', 'dashboard')
      if (ctx.signal.aborted) return
      run.value = ''
    }
    const nextPlan = await courseStarts(ctx)
    if (ctx.signal.aborted) return
    plan.value = nextPlan
    emit('loaded', nextPlan.items.length)
  } catch {
    if (!ctx.signal.aborted) {
      if (save && !saved) {
        saveError.value = 'Zuständigkeit konnte nicht gespeichert werden. Bitte erneut versuchen.'
      } else {
        error.value = true
      }
    }
  } finally {
    if (activeController === controller) busy.value = false
  }
}
watch(
  [() => props.ctx, () => props.refreshTick],
  () => {
    void load()
  },
  { immediate: true },
)
</script>
<template>
  <component
    :is="embedded ? 'div' : UCard"
    id="course-starts"
    :class="embedded ? 'grid gap-3 text-sm' : portalCardClass({ accent: 'peach' })"
    v-bind="embedded ? {} : { ui: { body: 'grid gap-3 p-4 text-sm' } }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 v-if="!embedded" class="font-display font-semibold">Kursstart und Zuständigkeiten</h2>
      <p v-else class="text-xs text-muted">
        Standardmäßig übernimmt das Management-Team die Kursbereitschaft gemeinsam. Eine einzelne Zuordnung
        ist optional.
      </p>
      <ExportButton
        v-if="plan?.items.length"
        format="csv"
        :disabled="!filteredItems.length"
        @click="exportStartsCsv"
      >
        CSV
      </ExportButton>
    </div>
    <p v-if="!embedded" class="text-xs text-muted">
      Standardmäßig übernimmt das Management-Team die Kursbereitschaft gemeinsam. Eine einzelne Zuordnung ist
      optional.
    </p>
    <AsyncState v-if="error && !plan" state="unavailable" @retry="load()" />
    <AsyncState v-else-if="!plan" state="loading" />
    <template v-else>
      <UAlert
        v-if="error"
        color="error"
        variant="subtle"
        role="alert"
        description="Aktualisierung fehlgeschlagen. Der zuletzt geladene Stand bleibt sichtbar."
      >
        <template #actions>
          <UButton color="neutral" variant="outline" size="sm" :disabled="busy" @click="load()">
            Erneut laden
          </UButton>
        </template>
      </UAlert>
      <UAlert v-if="saveError" color="error" variant="subtle" role="alert" :description="saveError" />
      <p v-if="!plan.items.length" class="text-muted">Keine anstehenden Kursstarts.</p>
      <template v-else>
        <div class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
          <SearchField
            v-model="search"
            label="Kursstarts durchsuchen"
            placeholder="Kurs oder verantwortliche Person"
          />
          <USelect
            :model-value="toSelectValue(statusFilter)"
            :items="statusFilterItems"
            value-key="value"
            label-key="label"
            aria-label="Startstatus filtern"
            class="min-w-44"
            @update:model-value="onStatusFilterChange"
          />
        </div>
        <p v-if="!filteredItems.length" class="text-xs text-muted">
          Keine Kursstarts entsprechen den aktuellen Filtern.
        </p>
        <div
          v-for="course in filteredItems"
          :key="course.id"
          class="grid gap-2 border-t border-hairline/80 pt-3"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <NuxtLink class="font-medium underline" :to="{ path: '/courses', query: { run: course.id } }">{{
              course.title
            }}</NuxtLink>
            <div class="flex flex-wrap items-center gap-2">
              <UBadge :color="statusColor(course.status)" variant="subtle">{{
                statuses[course.status]
              }}</UBadge>
              <span v-if="course.starts_at" class="text-xs text-muted tabular-nums">
                {{ dateTime(course.starts_at, 'de', course.time_zone) }}
              </span>
            </div>
          </div>
          <p class="text-muted tabular-nums">
            {{ course.responsible ?? 'Management (Team)' }}
            {{ course.backup ? ' · Vertretung ' + course.backup : '' }}
            {{ course.deadline ? ' · Frist ' + dateTime(course.deadline, 'de', course.time_zone) : '' }}
          </p>
          <p v-if="course.missing.length">
            Offen · {{ course.missing.map((item) => checkLabels[item]).join(', ') }}
          </p>
          <div v-if="plan.can_manage" class="grid gap-2">
            <UButton
              v-if="run !== course.id"
              class="min-h-11 lg:min-h-9 justify-self-start rounded-full"
              color="neutral"
              variant="outline"
              size="sm"
              :disabled="busy"
              @click="edit(course)"
            >
              Zuständigkeit zuweisen / ändern
            </UButton>
            <form v-else class="flex flex-wrap items-end gap-2" @submit.prevent="load(true)">
              <label class="grid gap-1 text-xs font-medium">
                Verantwortlich
                <USelect
                  :model-value="toSelectValue(owner)"
                  :items="ownerItems"
                  value-key="value"
                  label-key="label"
                  class="min-w-44"
                  @update:model-value="owner = fromSelectValue($event)"
                />
              </label>
              <label class="grid gap-1 text-xs font-medium">
                Vertretung
                <USelect
                  :model-value="toSelectValue(backup)"
                  :items="backupItems"
                  value-key="value"
                  label-key="label"
                  class="min-w-44"
                  @update:model-value="backup = fromSelectValue($event)"
                />
              </label>
              <UButton
                type="submit"
                color="primary"
                variant="solid"
                class="rounded-full"
                :disabled="busy || !owner || owner === backup"
              >
                Speichern
              </UButton>
              <UButton
                type="button"
                color="neutral"
                variant="ghost"
                class="rounded-full"
                :disabled="busy"
                @click="run = ''"
              >
                Abbrechen
              </UButton>
            </form>
          </div>
        </div>
      </template>
    </template>
  </component>
</template>
