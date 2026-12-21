<script setup lang="ts">
import { onScopeDispose, ref, shallowRef, watch } from 'vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import CoursePlanForm from '~/components/organisms/CoursePlanForm.vue'
import Button from '~/components/ui/Button.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { courseTitle, type CourseDetail } from '~/lib/course-library'
import { companyLimit, type Company } from '~/lib/company-directory'
import { readTemplates, templateLimit, type CourseTemplate } from '~/lib/template-library'
import {
  mayPlan,
  planCompanies,
  planningFailure,
  runDraft,
  saveRun,
  seriesPayload,
  planSeries,
  unconfirmed,
  type SeriesDraft,
  type SeriesResult,
} from '~/lib/course-planning'

const props = defineProps<{ mode: 'single' | 'series'; run?: CourseDetail; template?: CourseTemplate }>()
const emit = defineEmits<{ close: []; saved: [ids: string[]] }>()
const client = usePortal()
const { session, permissions } = usePortalAuth()
const initial = session.value
const controller = new AbortController()
const { signal } = controller
const ctx =
  client && initial && mayPlan(permissions.value)
    ? { client, session: initial, permissions: permissions.value, signal }
    : undefined
onScopeDispose(() => controller.abort())
watch([() => session.value?.access_token, () => permissions.value.join(',')], () => {
  controller.abort()
  emit('close')
})
const draft = ref(runDraft(props.run, props.template))
const count = ref('2')
const weeks = ref('1')
const templates = shallowRef<CourseTemplate[]>(props.template ? [props.template] : [])
const companies = shallowRef<Company[]>([])
const moreTemplates = ref(false)
const moreCompanies = ref(false)
const loading = ref(0)
const busy = ref(false)
const uncertain = ref(false)
const failure = ref('')
type Source = 'companies' | 'templates'
const loadErrors = ref<Source[]>([])
const sourceNames = { companies: 'Firmen', templates: 'Vorlagen' }
const review = shallowRef<{ body: SeriesDraft; request: string; result: SeriesResult }>()
const reasons = { session: 'Zeitüberschneidung', class: 'Klasse belegt', room: 'Raum belegt' }
const format = new Intl.DateTimeFormat('de-DE', { dateStyle: 'medium', timeStyle: 'short' })
let templateCursor: string | undefined
let companyCursor: string | undefined

async function load(kind: Source) {
  if (!ctx) return
  loadErrors.value = loadErrors.value.filter((source) => source !== kind)
  loading.value++
  try {
    if (kind === 'templates') {
      const rows = await readTemplates(ctx, templateCursor)
      templateCursor = rows.at(-1)?.id
      templates.value = templates.value.concat(rows.filter((t) => t.id !== props.template?.id))
      moreTemplates.value = rows.length === templateLimit
    } else {
      const rows = await planCompanies(ctx, companyCursor)
      companyCursor = rows.at(-1)?.id
      companies.value = companies.value.concat(rows.filter((c) => !c.archived_at))
      moreCompanies.value = rows.length === companyLimit
    }
  } catch {
    if (!signal.aborted) loadErrors.value.push(kind)
  } finally {
    loading.value--
  }
}
if (!props.run && ctx) {
  void load('companies')
  void load('templates')
}

async function submit() {
  if (!ctx || busy.value || loading.value || uncertain.value || review.value?.result.conflicts.length) return
  if (
    !props.run &&
    (!templates.value.some(
      (t) =>
        t.id === draft.value.template &&
        !t.archived_at &&
        (!t.owner_organisation_id || t.owner_organisation_id === draft.value.company),
    ) ||
      (draft.value.company && !companies.value.some((c) => c.id === draft.value.company)))
  ) {
    failure.value = 'Bitte eine gültige Vorlage und bei Bedarf eine Firma auswählen.'
    return
  }
  busy.value = true
  failure.value = ''
  try {
    if (props.mode === 'single') {
      const id = await saveRun(ctx, draft.value, props.run)
      if (!signal.aborted) emit('saved', [id])
      return
    }
    const reviewed = review.value
    const body = reviewed?.body ?? seriesPayload(draft.value, Number(count.value), Number(weeks.value))
    const result = await planSeries(ctx, body, reviewed?.request ?? null)
    if (signal.aborted) return
    if (result.run_ids.length) emit('saved', result.run_ids)
    else review.value = { body, result, request: reviewed?.request ?? crypto.randomUUID() }
  } catch (error) {
    if (signal.aborted) return
    failure.value = planningFailure(error)
    if (props.mode === 'single' && failure.value === unconfirmed) uncertain.value = true
  } finally {
    busy.value = false
  }
}
function close() {
  if (!busy.value) emit('close')
}
function adjust() {
  review.value = undefined
  failure.value = ''
}
</script>

<template>
  <PanelDrawer
    open
    :title="mode === 'series' ? 'Kursserie planen' : run ? 'Durchführung bearbeiten' : 'Durchführung planen'"
    :description="run ? courseTitle(run) : 'Neue Durchführungen werden als Entwurf angelegt.'"
    @update:open="!$event && close()"
  >
    <form v-if="ctx" class="grid min-w-0 gap-4 text-sm" @submit.prevent="submit">
      <div v-if="review" class="space-y-4">
        <h3 class="font-semibold">
          {{ review.body.p_runs.length }} Durchführungen · {{ review.body.p_time_zone }}
        </h3>
        <p v-if="review.result.conflicts.length" role="alert" class="text-danger">
          Es bestehen Konflikte. Bitte passe die Termine an.
        </p>
        <ol class="space-y-4">
          <li
            v-for="(row, index) in review.body.p_runs"
            :key="index"
            class="rounded-lg border border-hairline p-3"
          >
            <h4 class="mb-1 font-medium">Durchführung {{ index + 1 }}</h4>
            <p v-for="slot in row.sessions" :key="slot.starts_at" class="text-xs tabular-nums">
              {{ format.formatRange(new Date(slot.starts_at), new Date(slot.ends_at)) }}
            </p>
            <p
              v-for="conflict in review.result.conflicts.filter((c) => c.run_no === index + 1)"
              :key="conflict.session_no + '-' + conflict.reason"
              class="text-danger"
            >
              Termin {{ conflict.session_no }} · {{ reasons[conflict.reason] }}
            </p>
          </li>
        </ol>
      </div>
      <CoursePlanForm
        v-else
        v-model="draft"
        v-model:count="count"
        v-model:weeks="weeks"
        :disabled="busy || uncertain"
        :editing="!!run"
        :series="mode === 'series'"
        :templates="templates"
        :companies="companies"
        :more-templates="moreTemplates"
        :more-companies="moreCompanies"
        :loading="!!loading"
        @more-templates="load('templates')"
        @more-companies="load('companies')"
      />
      <div v-for="source in loadErrors" :key="source" role="alert" class="space-y-2">
        <p class="text-danger">{{ sourceNames[source] }} konnten nicht geladen werden.</p>
        <Button variant="outline" :disabled="busy || !!loading" @click="load(source)"
          >{{ sourceNames[source] }} erneut laden</Button
        >
      </div>
      <p v-if="failure" role="alert" class="text-danger">{{ failure }}</p>
      <div class="flex flex-wrap gap-2">
        <Button
          type="submit"
          :disabled="busy || uncertain || !!loading || !!review?.result.conflicts.length"
          >{{
            busy
              ? 'Bitte warten …'
              : mode === 'single'
                ? 'Speichern'
                : review
                  ? 'Serie anlegen'
                  : 'Termine prüfen'
          }}</Button
        >
        <Button v-if="review" variant="outline" :disabled="busy || failure === unconfirmed" @click="adjust"
          >Anpassen</Button
        >
        <Button variant="ghost" :disabled="busy" @click="close">Abbrechen</Button>
      </div>
    </form>
    <p v-else role="alert">Keine Berechtigung für die Kursplanung.</p>
  </PanelDrawer>
</template>
