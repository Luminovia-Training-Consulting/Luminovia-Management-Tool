<script setup lang="ts">
import { computed } from 'vue'
import { CalendarDays, Copy, Layers, MoreHorizontal, Pencil, Trash2 } from 'lucide-vue-next'
import type { CourseDetail } from '~/lib/course-library'
import type { RunPlan } from '~/lib/template-removal'
import TemplateReview from '~/components/organisms/TemplateReview.vue'
import Button from '~/components/ui/Button.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'

const props = defineProps<{
  course?: CourseDetail
  canPlan: boolean
  manageOrders: boolean
  canRemove?: boolean
  deleteLoading?: boolean
  reviewing: boolean
  allowed: boolean
  saving: boolean
  duplicating?: boolean
  checking: boolean
  hasAttempt: boolean
  hasPendingSelected: boolean
  plan?: RunPlan
  failure: string
  previewError: string
}>()

const acknowledged = defineModel<boolean>('acknowledged', { required: true })
const confirmation = defineModel<string>('confirmation', { required: true })

const emit = defineEmits<{
  edit: [run: CourseDetail]
  adminEdit: [run: CourseDetail]
  duplicate: [run: CourseDetail]
  openTemplates: [run: CourseDetail]
  cancel: []
  confirm: []
  review: []
}>()

const busyOrPending = computed(() => props.saving || props.hasAttempt || props.hasPendingSelected)
const showDeleteButton = computed(
  () => !props.reviewing && Boolean(props.course) && (props.allowed || Boolean(props.canRemove)),
)
const deleteDisabledReason = computed(() => {
  if (props.allowed) return ''
  if (props.failure) return 'Löschberechtigung konnte nicht geprüft werden.'
  if (props.saving) return 'Löschvorgang wird ausgeführt …'
  if (props.hasAttempt || props.hasPendingSelected) return 'Ein Löschvorgang für diesen Kurs läuft bereits.'
  if (props.deleteLoading) return 'Löschberechtigung wird geprüft …'
  return 'Löschen ist derzeit nicht verfügbar.'
})

const canEditRun = computed(() =>
  Boolean(!props.reviewing && props.canPlan && props.course?.template_id && !props.course.jobs.length),
)
const canEditLinkedDates = computed(() =>
  Boolean(
    !props.reviewing &&
    !canEditRun.value &&
    props.manageOrders &&
    props.course &&
    !props.course.archived_at &&
    props.course.jobs.length === 1 &&
    props.course.jobs[0]?.status !== 'archived',
  ),
)

const secondaryMenuItems = computed<MenuActionItem[]>(() => {
  const course = props.course
  if (!course || props.reviewing) return []
  const items: MenuActionItem[] = []
  if (canEditRun.value) {
    items.push({
      key: 'edit',
      label: 'Durchführung bearbeiten',
      icon: CalendarDays,
      disabled: busyOrPending.value,
    })
  } else if (canEditLinkedDates.value) {
    items.push({
      key: 'edit',
      label: 'Kurstermine ändern',
      icon: CalendarDays,
      disabled: busyOrPending.value,
    })
  }
  if (props.canPlan) {
    items.push({
      key: 'duplicate',
      label: props.duplicating ? 'Wird dupliziert …' : 'Duplizieren',
      icon: Copy,
      disabled: busyOrPending.value || Boolean(props.duplicating),
    })
    if (course.template_id) {
      items.push({
        key: 'templates',
        label: 'Kursvorlagen verwalten',
        icon: Layers,
      })
    }
  }
  if (showDeleteButton.value) {
    items.push({
      key: 'delete',
      label: props.deleteLoading && !props.allowed ? 'Löschen wird geprüft …' : 'Durchführung löschen',
      icon: Trash2,
      destructive: true,
      disabled: !props.allowed,
      separatorBefore: items.length > 0,
    })
  }
  return items
})

function onMenuAction(key: string) {
  const course = props.course
  if (!course) return
  if (key === 'edit') emit('edit', course)
  else if (key === 'duplicate') emit('duplicate', course)
  else if (key === 'templates') emit('openTemplates', course)
  else if (key === 'delete') emit('review')
}
</script>

<template>
  <div class="flex flex-wrap items-center gap-2.5 border-b border-hairline/70 pb-4">
    <p v-if="failure" role="alert" class="text-sm text-danger xl:hidden">{{ failure }}</p>
    <p v-if="saving" role="status" class="text-sm xl:hidden">Löschvorgang wird geprüft …</p>
    <TemplateReview
      v-if="reviewing"
      v-model:acknowledged="acknowledged"
      v-model:confirmation="confirmation"
      run
      :linked="[]"
      :busy="checking"
      :plan="plan"
      :failure="previewError"
      @cancel="emit('cancel')"
      @confirm="emit('confirm')"
      @retry="emit('review')"
    />
    <template v-else>
      <Button
        v-if="canPlan && course"
        variant="brand"
        size="sm"
        shape="pill"
        :disabled="busyOrPending"
        @click="emit('adminEdit', course)"
      >
        <Pencil class="size-4" aria-hidden="true" />
        Kurs &amp; Auftrag bearbeiten
      </Button>
      <DropdownMenu
        v-if="secondaryMenuItems.length"
        :items="secondaryMenuItems"
        align="start"
        label="Weitere Aktionen"
        @select="onMenuAction"
      >
        <template #trigger>
          <Button type="button" variant="outline" size="sm" shape="pill" :disabled="saving">
            <MoreHorizontal class="size-4" aria-hidden="true" />
            Aktionen
          </Button>
        </template>
      </DropdownMenu>
      <p
        v-if="!canEditRun && !canEditLinkedDates && canPlan && course?.jobs.length"
        class="text-xs text-muted-foreground"
      >
        Änderungen an verknüpften Durchführungen erfordern eine Prüfung der Aufträge.
      </p>
      <span v-if="showDeleteButton && !allowed && deleteDisabledReason" class="text-xs text-muted-foreground">
        {{ deleteDisabledReason }}
      </span>
    </template>
  </div>
</template>
