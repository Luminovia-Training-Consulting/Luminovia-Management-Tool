<script setup lang="ts">
import { useRouter } from '#app'
import { computed, defineAsyncComponent, onScopeDispose, shallowRef, watch } from 'vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { canManageTemplates, templatePlanningBudget } from '~/lib/course-planning'
import { fetchPortalQuery } from '~/lib/query-client'
const CoursePlanner = defineAsyncComponent(() => import('./CoursePlanner.vue'))
const TemplateEditor = defineAsyncComponent(() => import('./TemplateEditor.vue'))
import { templateName, type CourseTemplate } from '~/lib/template-library'
import type { TemplatePlan } from '~/lib/template-removal'
import TemplateDetailPanel from '~/components/organisms/TemplateDetailPanel.vue'

const props = defineProps<{
  selected?: CourseTemplate
  owners: ReadonlyMap<string, string>
  roles: readonly string[]
  canPlan: boolean
  showActions: boolean
  reviewing: boolean
  removable: boolean
  saving: boolean
  duplicating?: boolean
  checking: boolean
  plan?: TemplatePlan
  linked: { id: string }[]
  reviewError: string
}>()

const editor = defineModel<'new' | 'edit' | 'single' | 'series' | undefined>('editor', { required: true })
const acknowledged = defineModel<boolean>('acknowledged', { required: true })
const confirmation = defineModel<string>('confirmation', { required: true })

const emit = defineEmits<{
  deselect: []
  confirm: []
  cancelReview: []
  preview: [row: CourseTemplate]
  duplicate: [row: CourseTemplate]
  saved: []
}>()

const router = useRouter()
const client = usePortal()
const { session, permissions } = usePortalAuth()

const ownerName = computed(() =>
  props.selected?.owner_organisation_id ? (props.owners.get(props.selected.owner_organisation_id) ?? '') : '',
)

const budget = shallowRef<{ amount: number; currency: string; rate_unit?: string } | null>(null)
let budgetController: AbortController | undefined

watch(
  [() => props.selected?.id, () => session.value?.user.id, () => props.roles.join(',')],
  async ([templateId]) => {
    budgetController?.abort()
    budgetController = undefined
    budget.value = null
    if (!templateId || !client || !session.value || !canManageTemplates(permissions.value, props.roles)) {
      return
    }
    const controller = new AbortController()
    budgetController = controller
    const currentSession = session.value
    try {
      const result = await fetchPortalQuery(
        {
          userId: currentSession.user.id,
          key: `templates:budget:${templateId}`,
          ttlMs: 30_000,
          signal: controller.signal,
        },
        (signal) =>
          templatePlanningBudget(
            {
              client,
              session: currentSession,
              permissions: permissions.value,
              roles: props.roles,
              signal,
            },
            templateId,
          ),
      )
      if (!controller.signal.aborted) budget.value = result
    } catch {
      // Planning budget display is best-effort and must not block the template inspector.
    }
  },
  { immediate: true },
)

onScopeDispose(() => {
  budgetController?.abort()
})

function planned(ids: string[]) {
  editor.value = undefined
  void router.push({ path: '/courses', query: { run: ids[0], view: 'course' } })
}
</script>

<template>
  <UModal
    :open="!!selected && !editor"
    :title="selected ? templateName(selected) : 'Vorlage'"
    :description="
      selected?.owner_organisation_id ? ownerName || 'Unternehmen' : selected ? 'Plattform' : undefined
    "
    :ui="{ content: 'max-h-[92dvh] w-[min(60rem,calc(100%-2rem))] max-w-none' }"
    @update:open="!$event && $emit('deselect')"
  >
    <template #body>
      <div v-if="selected" class="grid gap-4">
        <div class="flex flex-wrap gap-2">
          <UBadge color="neutral" variant="soft">{{ selected.archived_at ? 'Archiviert' : 'Aktiv' }}</UBadge>
          <UBadge color="neutral" variant="outline">{{
            selected.exam_required ? 'Mit Prüfung' : 'Ohne Prüfung'
          }}</UBadge>
        </div>
        <TemplateDetailPanel
          v-model:acknowledged="acknowledged"
          v-model:confirmation="confirmation"
          :selected="selected"
          :show-actions="showActions"
          :can-plan="canPlan"
          :owner-name="ownerName"
          :budget="budget"
          :reviewing="reviewing"
          :removable="removable"
          :saving="saving"
          :duplicating="duplicating"
          :checking="checking"
          :plan="plan"
          :linked="linked"
          :review-error="reviewError"
          @edit="editor = 'edit'"
          @duplicate="$emit('duplicate', $event)"
          @plan="editor = $event"
          @export-json="(row) => void router.push({ path: '/courses/exchange', query: { template: row.id } })"
          @open-courses="(row) => void router.push({ path: '/courses', query: { template: row.id } })"
          @confirm="$emit('confirm')"
          @cancel-review="$emit('cancelReview')"
          @preview="$emit('preview', $event)"
        />
      </div>
    </template>
  </UModal>
  <TemplateEditor
    v-if="editor === 'new' || editor === 'edit'"
    :item="editor === 'edit' ? selected : undefined"
    @close="editor = undefined"
    @saved="$emit('saved')"
  />
  <CoursePlanner
    v-else-if="editor && selected"
    :mode="editor"
    :template="selected"
    @close="editor = undefined"
    @saved="planned"
  />
</template>
