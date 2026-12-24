<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { dateTime } from '../../../shared/courses/dates'
import type { AdminContext } from '~/lib/admin'
import { courseStarts, setStart, type StartPlan } from '~/lib/control'
import { checkLabels } from '~/lib/course-readiness'
import { downloadCsv } from '~/lib/csv-export'
import { invalidateDomainCache } from '~/lib/query-cache'
import ExportButton from '~/components/atoms/ExportButton.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Disclosure from '~/components/ui/Disclosure.vue'
import Select from '~/components/ui/Select.vue'
const props = withDefaults(defineProps<{ ctx: AdminContext; embedded?: boolean }>(), { embedded: false })
const emit = defineEmits<{ loaded: [count: number] }>()
let activeController: AbortController | undefined
onScopeDispose(() => activeController?.abort())
const plan = shallowRef<StartPlan>()
const busy = ref(false),
  error = ref(false),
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
function statusVariant(status: keyof typeof statuses) {
  if (status === 'ready') return 'success'
  if (status === 'overdue') return 'destructive'
  if (status === 'pending') return 'warning'
  return 'neutral'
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
  run.value = course.id
  owner.value = course.responsible_id ?? ''
  backup.value = course.backup_id ?? ''
}
async function load(save = false) {
  if (busy.value) return
  activeController?.abort()
  const controller = new AbortController()
  activeController = controller
  const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
  busy.value = true
  error.value = false
  try {
    if (save && plan.value) {
      await setStart(ctx, plan.value, run.value, owner.value, backup.value)
      invalidateDomainCache('course-', 'dashboard')
    }
    if (ctx.signal.aborted) return
    run.value = ''
    const nextPlan = await courseStarts(ctx)
    if (ctx.signal.aborted) return
    plan.value = nextPlan
    emit('loaded', nextPlan.items.length)
  } catch {
    if (!ctx.signal.aborted) error.value = true
  } finally {
    if (activeController === controller) busy.value = false
  }
}
watch(
  () => props.ctx,
  () => {
    void load()
  },
  { immediate: true },
)
</script>
<template>
  <component
    :is="embedded ? 'div' : Card"
    id="course-starts"
    v-bind="embedded ? {} : { accent: 'peach' }"
    :class="embedded ? 'grid gap-3 text-sm' : 'grid gap-3 rounded-2xl p-4 text-sm'"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 v-if="!embedded" class="font-display font-semibold">Kursstart und Zuständigkeiten</h2>
      <p v-else class="text-xs text-muted-foreground">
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
    <p v-if="!embedded" class="text-xs text-muted-foreground">
      Standardmäßig übernimmt das Management-Team die Kursbereitschaft gemeinsam. Eine einzelne Zuordnung ist
      optional.
    </p>
    <AsyncState v-if="error" state="unavailable" @retry="load()" />
    <AsyncState v-else-if="!plan" state="loading" />
    <p v-else-if="!plan.items.length" class="text-muted-foreground">Keine anstehenden Kursstarts.</p>
    <template v-else>
      <div class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
        <SearchField
          v-model="search"
          label="Kursstarts durchsuchen"
          placeholder="Kurs oder verantwortliche Person"
        />
        <Select v-model="statusFilter" aria-label="Startstatus filtern">
          <option value="all">Alle Status ({{ plan.items.length }})</option>
          <option v-for="(label, key) in statuses" :key="key" :value="key">{{ label }}</option>
        </Select>
      </div>
      <p v-if="!filteredItems.length" class="text-xs text-muted-foreground">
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
            <Badge :variant="statusVariant(course.status)">{{ statuses[course.status] }}</Badge>
            <span v-if="course.starts_at" class="text-xs text-muted-foreground tabular-nums">
              {{ dateTime(course.starts_at, 'de', course.time_zone) }}
            </span>
          </div>
        </div>
        <p class="text-muted-foreground tabular-nums">
          {{ course.responsible ?? 'Management (Team)' }}
          {{ course.backup ? ' · Vertretung ' + course.backup : '' }}
          {{ course.deadline ? ' · Frist ' + dateTime(course.deadline, 'de', course.time_zone) : '' }}
        </p>
        <p v-if="course.missing.length">
          Offen · {{ course.missing.map((item) => checkLabels[item]).join(', ') }}
        </p>
        <Disclosure
          v-if="plan.can_manage"
          label="Optionale Einzelzuständigkeit"
          trigger-class="text-xs text-muted-foreground"
          content-class="pt-2"
        >
          <Button
            v-if="run !== course.id"
            class="justify-self-start"
            variant="outline"
            size="sm"
            shape="pill"
            :disabled="busy"
            @click="edit(course)"
            >Zuständigkeit ändern</Button
          >
          <form v-else class="flex flex-wrap items-end gap-2" @submit.prevent="load(true)">
            <label class="grid gap-1 text-xs font-medium"
              >Verantwortlich<Select v-model="owner" required
                ><option value="">Bitte auswählen</option>
                <option v-for="person in plan.staff" :key="person.id" :value="person.id">
                  {{ person.name }}
                </option></Select
              ></label
            >
            <label class="grid gap-1 text-xs font-medium"
              >Vertretung<Select v-model="backup"
                ><option value="">Keine</option>
                <option
                  v-for="person in plan.staff"
                  :key="person.id"
                  :value="person.id"
                  :disabled="owner === person.id"
                >
                  {{ person.name }}
                </option></Select
              ></label
            >
            <Button type="submit" shape="pill" :disabled="busy || !owner || owner === backup"
              >Speichern</Button
            >
            <Button variant="ghost" shape="pill" :disabled="busy" @click="run = ''">Abbrechen</Button>
          </form>
        </Disclosure>
      </div>
    </template>
  </component>
</template>
