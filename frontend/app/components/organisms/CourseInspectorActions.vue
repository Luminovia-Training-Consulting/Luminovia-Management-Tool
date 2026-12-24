<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed } from 'vue'
import type { CourseDetail } from '~/lib/course-library'
import type { RunPlan } from '~/lib/template-removal'
import TemplateReview from '~/components/organisms/TemplateReview.vue'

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

const secondaryMenuItems = computed<DropdownMenuItem[][]>(() => {
  const course = props.course
  if (!course || props.reviewing) return []
  const mainItems: DropdownMenuItem[] = []
  const dangerItems: DropdownMenuItem[] = []
  if (canEditRun.value) {
    mainItems.push({
      label: 'Durchführung bearbeiten',
      icon: 'i-lucide-calendar-days',
      disabled: busyOrPending.value,
      onSelect: () => emit('edit', course),
    })
  } else if (canEditLinkedDates.value) {
    mainItems.push({
      label: 'Kurstermine ändern',
      icon: 'i-lucide-calendar-days',
      disabled: busyOrPending.value,
      onSelect: () => emit('edit', course),
    })
  }
  if (props.canPlan) {
    mainItems.push({
      label: props.duplicating ? 'Wird dupliziert …' : 'Duplizieren',
      icon: 'i-lucide-copy',
      disabled: busyOrPending.value || Boolean(props.duplicating),
      onSelect: () => emit('duplicate', course),
    })
    if (course.template_id) {
      mainItems.push({
        label: 'Kursvorlagen verwalten',
        icon: 'i-lucide-layers',
        onSelect: () => emit('openTemplates', course),
      })
    }
  }
  if (showDeleteButton.value) {
    dangerItems.push({
      label: props.deleteLoading && !props.allowed ? 'Löschen wird geprüft …' : 'Durchführung löschen',
      icon: 'i-lucide-trash-2',
      color: 'error',
      disabled: !props.allowed,
      onSelect: () => emit('review'),
    })
  }
  if (!mainItems.length && !dangerItems.length) return []
  const groups: DropdownMenuItem[][] = [[{ type: 'label', label: 'Weitere Aktionen' }]]
  if (mainItems.length) groups.push(mainItems)
  if (dangerItems.length) groups.push(dangerItems)
  return groups
})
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
      <UButton
        v-if="canPlan && course"
        color="primary"
        variant="solid"
        size="sm"
        icon="i-lucide-pencil"
        class="rounded-full bg-linear-110 from-brand to-brand-deep text-white shadow-sm shadow-brand/25 hover:shadow-md hover:brightness-110"
        :disabled="busyOrPending"
        @click="emit('adminEdit', course)"
      >
        Kurs &amp; Auftrag bearbeiten
      </UButton>
      <UDropdownMenu
        v-if="secondaryMenuItems.length"
        :items="secondaryMenuItems"
        :content="{ align: 'start' }"
      >
        <UButton
          type="button"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-ellipsis"
          class="rounded-full"
          :disabled="saving"
        >
          Aktionen
        </UButton>
      </UDropdownMenu>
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
