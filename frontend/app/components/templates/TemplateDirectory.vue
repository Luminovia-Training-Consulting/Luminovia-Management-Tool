<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { Trash2 } from 'lucide-vue-next'
import { useRouter } from '#app'
import CoursePlanner from './CoursePlanner.vue'
import TemplateEditor from './TemplateEditor.vue'
import { mayPlan } from '~/lib/course-planning'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import TemplateRow from '~/components/molecules/TemplateRow.vue'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import TemplateReview from '~/components/organisms/TemplateReview.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import {
  readTemplates,
  templateLimit,
  templateName,
  type CourseTemplate,
  type TemplateContext,
} from '~/lib/template-library'
import {
  confirmTemplate,
  mayReview,
  resumeTemplate,
  reviewTemplate,
  templateAccess,
  templateAttempt,
  templateFailure,
  templateOperations,
  type TemplateAccess,
  type TemplateAttempt,
  type TemplatePlan,
  type TemplateReceipt,
} from '~/lib/template-removal'

const client = usePortal()
const router = useRouter()
const editor = ref<'new' | 'edit' | 'single' | 'series'>()
function saved() {
  retry.value++
  success.value = 'Vorlage gespeichert.'
}
function planned(ids: string[]) {
  editor.value = undefined
  void router.push({ path: '/courses', query: { run: ids[0], view: 'course' } })
}
const { session, permissions } = usePortalAuth()
const search = ref('')
const rows = shallowRef<CourseTemplate[]>([])
const more = ref(false)
const loading = ref(false)
const listFailure = ref<'denied' | 'unavailable'>()
const selected = shallowRef<CourseTemplate>()
const authority = shallowRef<TemplateAccess>()
const pending = shallowRef<TemplateReceipt[]>([])
const uncertain = shallowRef<TemplateAttempt>()
const reviewing = ref(false)
const checking = ref(false)
const saving = ref(false)
const acknowledged = ref(false)
const confirmation = ref('')
const plan = shallowRef<TemplatePlan>()
const linked = shallowRef<{ id: string }[]>([])
const reviewError = ref('')
const operationError = ref('')
const success = ref('')
const accessError = ref('')
const retry = ref(0)
let context: TemplateContext | undefined
let previewRequest: AbortController | undefined

const visible = computed(() => {
  const term = search.value.trim().toLocaleLowerCase('de')
  return rows.value
    .filter((row) => templateName(row).toLocaleLowerCase('de').includes(term))
    .sort((a, b) => templateName(a).localeCompare(templateName(b), 'de'))
})
const explanations = {
  denied: 'Für diese Vorlage fehlt die Löschberechtigung oder die Vorlage ist noch in Verwendung.',
  session: 'Die Anmeldung hat sich geändert. Bitte melde dich erneut an.',
  changed: 'Die Vorschau ist abgelaufen oder der Löschumfang hat sich geändert. Prüfe die Vorlage erneut.',
  unavailable: 'Der Löschdienst ist momentan nicht verfügbar.',
}

function cancelReview() {
  previewRequest?.abort()
  reviewing.value = checking.value = acknowledged.value = false
  confirmation.value = reviewError.value = ''
  plan.value = undefined
  linked.value = []
}
function select(row?: CourseTemplate) {
  cancelReview()
  selected.value = row
}

async function load() {
  const ctx = context
  if (!ctx || loading.value) return
  loading.value = true
  listFailure.value = undefined
  try {
    const batch = await readTemplates(ctx, rows.value.at(-1)?.id)
    if (ctx.signal.aborted) return
    rows.value = [...rows.value, ...batch]
    more.value = batch.length === templateLimit
  } catch (error) {
    if (ctx.signal.aborted) return
    listFailure.value = templateFailure(error) === 'unavailable' ? 'unavailable' : 'denied'
    if (listFailure.value === 'denied') {
      select()
      rows.value = []
      more.value = false
    }
  } finally {
    if (!ctx.signal.aborted) loading.value = false
  }
}

async function loadAuthority(ctx: TemplateContext) {
  try {
    const access = await templateAccess(ctx)
    if (!access.kinds.includes('course_template')) return
    const operations = await templateOperations(ctx)
    if (!ctx.signal.aborted) {
      authority.value = access
      pending.value = operations
    }
  } catch (error) {
    if (!ctx.signal.aborted) accessError.value = explanations[templateFailure(error)]
  }
}

watch(
  [() => session.value?.access_token, () => permissions.value.join(','), retry],
  (_, __, cleanup) => {
    const controller = new AbortController()
    cleanup(() => {
      controller.abort()
      previewRequest?.abort()
    })
    select()
    editor.value = undefined
    search.value = success.value = accessError.value = operationError.value = ''
    saving.value = loading.value = more.value = false
    rows.value = []
    pending.value = []
    uncertain.value = undefined
    authority.value = undefined
    context = undefined
    if (!client || !session.value) {
      listFailure.value = 'denied'
      return
    }
    context = { client, session: session.value, signal: controller.signal }
    void load()
    void loadAuthority(context)
  },
  { immediate: true, flush: 'sync' },
)

function removable(row: CourseTemplate) {
  return mayReview(authority.value, row) && !uncertain.value && !pending.value.some((op) => op.id === row.id)
}

async function preview(row: CourseTemplate) {
  if (!context || saving.value || !removable(row)) return
  select(row)
  success.value = ''
  reviewing.value = checking.value = true
  previewRequest = new AbortController()
  const { signal } = previewRequest
  try {
    const result = await reviewTemplate({ ...context, signal }, row)
    if (signal.aborted) return
    linked.value = result.linked
    plan.value = result.plan
  } catch (error) {
    if (!signal.aborted) reviewError.value = explanations[templateFailure(error)]
  } finally {
    if (!signal.aborted) checking.value = false
  }
}

function confirm() {
  if (!plan.value || !selected.value || saving.value || !removable(selected.value)) return
  try {
    uncertain.value = templateAttempt(plan.value, selected.value.id, acknowledged.value, confirmation.value)
  } catch {
    reviewError.value = explanations.changed
    return
  }
  select()
  void execute()
}

async function execute(operation?: TemplateReceipt) {
  const ctx = context
  const attempt = uncertain.value
  if (!ctx || saving.value || (!operation && !attempt)) return
  saving.value = true
  success.value = operationError.value = ''
  try {
    const result = operation ? await resumeTemplate(ctx, operation) : await confirmTemplate(ctx, attempt!)
    if (ctx.signal.aborted) return
    if (!operation) uncertain.value = undefined
    pending.value = pending.value.filter((existing) => existing.operation_id !== result.operation_id)
    if (result.status !== 'completed') {
      pending.value = [...pending.value, result]
      return
    }
    if (selected.value?.id === result.id) select()
    rows.value = rows.value.filter((row) => row.id !== result.id)
    success.value = 'Die Kursvorlage wurde endgültig gelöscht.'
  } catch (error) {
    if (ctx.signal.aborted) return
    const reason = templateFailure(error)
    if (!operation && reason === 'changed') uncertain.value = undefined
    operationError.value = explanations[reason]
  } finally {
    if (!ctx.signal.aborted) saving.value = false
  }
}
</script>

<template>
  <div class="flex items-start gap-6">
    <section class="grid min-w-0 flex-1 gap-4" aria-label="Kursvorlagen">
      <div v-if="mayPlan(permissions)" class="flex flex-wrap gap-2">
        <Button :disabled="saving || reviewing" @click="editor = 'new'">Vorlage anlegen</Button>
        <Button variant="outline" as-child
          ><NuxtLink to="/courses/exchange">JSON-Import / Export</NuxtLink></Button
        >
      </div>
      <SearchField
        v-model="search"
        label="Geladene Vorlagen durchsuchen"
        placeholder="Geladene Vorlagen durchsuchen"
      />
      <Card v-if="accessError" class="space-y-2">
        <p role="alert">{{ accessError }}</p>
        <Button variant="outline" @click="retry++">Zugriff erneut prüfen</Button>
      </Card>
      <p v-if="success" role="status" class="text-success">{{ success }}</p>
      <p v-if="operationError" role="alert" class="text-danger">{{ operationError }}</p>
      <p v-if="saving" role="status">Löschvorgang wird geprüft …</p>
      <Card v-if="uncertain && !saving" class="space-y-3">
        <p>Der Abschluss ist unklar. Prüfe denselben Vorgang erneut.</p>
        <Button variant="outline" @click="execute()">Vorgang erneut prüfen</Button>
      </Card>
      <Card v-for="op in pending" :key="op.operation_id" class="space-y-3">
        <p>{{ op.status === 'failed' ? 'Löschung fehlgeschlagen' : 'Löschung ausstehend' }}</p>
        <p class="font-mono text-xs text-muted-foreground wrap-anywhere">{{ op.operation_id }}</p>
        <Button :disabled="saving" variant="outline" @click="execute(op)">Löschvorgang fortsetzen</Button>
      </Card>
      <Card class="min-w-0 space-y-3">
        <header class="flex items-center justify-between gap-2">
          <h2 class="font-semibold">Kursvorlagen</h2>
          <span class="text-xs text-muted-foreground" aria-live="polite"
            >{{ visible.length }} von {{ rows.length }} geladenen Vorlagen</span
          >
        </header>
        <ul v-if="visible.length" class="divide-y divide-hairline">
          <TemplateRow
            v-for="row in visible"
            :key="row.id"
            :item="row"
            :selected="selected?.id === row.id"
            :removable="removable(row)"
            :busy="saving"
            @select="select(row)"
            @review="preview(row)"
          />
        </ul>
        <AsyncState v-if="loading" state="loading" />
        <AsyncState v-else-if="listFailure" :state="listFailure" @retry="load" />
        <AsyncState v-else-if="!visible.length" state="empty" message="Keine passenden Vorlagen geladen." />
        <Button v-if="more && !loading && !listFailure" class="w-full" variant="outline" @click="load">
          Weitere Vorlagen laden
        </Button>
      </Card>
    </section>
    <DetailInspector
      :open="!!selected && !editor"
      :title="selected ? templateName(selected) : 'Vorlage'"
      @update:open="!$event && select()"
    >
      <template v-if="selected" #metadata>
        <Badge variant="secondary">{{ selected.archived_at ? 'Archiviert' : 'Aktiv' }}</Badge>
        <Badge variant="outline">{{ selected.exam_required ? 'Mit Prüfung' : 'Ohne Prüfung' }}</Badge>
      </template>
      <template v-if="selected">
        <div
          v-if="
            !reviewing && mayPlan(permissions) && !uncertain && !pending.some((op) => op.id === selected?.id)
          "
          class="flex flex-wrap gap-2"
        >
          <Button variant="outline" :disabled="saving" @click="editor = 'edit'">Vorlage bearbeiten</Button>
          <template v-if="!selected.archived_at">
            <Button :disabled="saving" @click="editor = 'single'">Durchführung planen</Button>
            <Button variant="outline" :disabled="saving" @click="editor = 'series'">Kursserie planen</Button>
          </template>
        </div>
        <TemplateReview
          v-if="reviewing"
          v-model:acknowledged="acknowledged"
          v-model:confirmation="confirmation"
          :plan="plan"
          :linked="linked"
          :busy="checking"
          :failure="reviewError"
          @confirm="confirm"
          @cancel="cancelReview"
          @retry="preview(selected)"
        />
        <Button
          v-else-if="removable(selected)"
          variant="outline"
          class="text-danger"
          :disabled="saving"
          @click="preview(selected)"
        >
          <Trash2 aria-hidden="true" />Vorlage löschen
        </Button>
        <dl class="space-y-4 text-sm">
          <div
            v-for="(value, label) in {
              Beschreibung: selected.description,
              Voraussetzungen: selected.prerequisites,
              Lerninhalte: selected.syllabus,
            }"
            :key="label"
          >
            <dt class="mb-1 font-semibold">{{ label }}</dt>
            <dd class="whitespace-pre-line wrap-anywhere">{{ value || 'Keine Angabe' }}</dd>
          </div>
        </dl>
      </template>
    </DetailInspector>
    <TemplateEditor
      v-if="editor === 'new' || editor === 'edit'"
      :item="editor === 'edit' ? selected : undefined"
      @close="editor = undefined"
      @saved="saved"
    />
    <CoursePlanner
      v-else-if="editor && selected"
      :mode="editor"
      :template="selected"
      @close="editor = undefined"
      @saved="planned"
    />
  </div>
</template>
