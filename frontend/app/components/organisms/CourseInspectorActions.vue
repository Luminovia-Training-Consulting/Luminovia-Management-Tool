<script setup lang="ts">
import { computed } from 'vue'
import { Copy, Pencil, Trash2 } from 'lucide-vue-next'
import { courseTitle, type CourseDetail } from '~/lib/course-library'
import type { RunPlan } from '~/lib/template-removal'
import TemplateReview from '~/components/organisms/TemplateReview.vue'
import Button from '~/components/ui/Button.vue'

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

defineEmits<{
  edit: [run: CourseDetail]
  adminEdit: [run: CourseDetail]
  duplicate: [run: CourseDetail]
  cancel: []
  confirm: []
  review: []
}>()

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
      @cancel="$emit('cancel')"
      @confirm="$emit('confirm')"
      @retry="$emit('review')"
    />
    <Button
      v-if="!reviewing && canPlan && course"
      variant="brand"
      size="sm"
      shape="pill"
      :disabled="saving || hasAttempt || hasPendingSelected"
      @click="$emit('adminEdit', course)"
    >
      <Pencil class="size-4" aria-hidden="true" />
      Kurs &amp; Auftrag bearbeiten
    </Button>
    <Button
      v-if="!reviewing && canPlan && course?.template_id && !course.jobs.length"
      :disabled="saving || hasAttempt || hasPendingSelected"
      variant="outline"
      @click="$emit('edit', course)"
      >Durchführung bearbeiten</Button
    >
    <Button
      v-else-if="
        !reviewing &&
        manageOrders &&
        course &&
        !course.archived_at &&
        course.jobs.length === 1 &&
        course.jobs[0]?.status !== 'archived'
      "
      variant="outline"
      :disabled="saving || hasAttempt || hasPendingSelected"
      @click="$emit('edit', course)"
      >Kurstermine ändern</Button
    >
    <p v-else-if="!reviewing && canPlan && course?.jobs.length" class="text-sm text-muted-foreground">
      Änderungen an verknüpften Durchführungen erfordern eine Prüfung der Aufträge.
    </p>
    <Button
      v-if="!reviewing && canPlan && course"
      variant="outline"
      :disabled="saving || duplicating || hasAttempt || hasPendingSelected"
      @click="$emit('duplicate', course)"
    >
      <Copy class="size-4" aria-hidden="true" />
      {{ duplicating ? 'Wird dupliziert …' : 'Duplizieren' }}
    </Button>
    <Button v-if="!reviewing && canPlan && course?.template_id" variant="outline" as-child>
      <NuxtLink :to="{ path: '/templates', query: { search: courseTitle(course) } }">
        Kursvorlagen verwalten
      </NuxtLink>
    </Button>
    <template v-if="showDeleteButton">
      <Button
        variant="outline"
        class="border-danger/35 text-danger hover:border-danger/60 hover:bg-danger/10 hover:text-danger"
        :disabled="!allowed"
        :title="deleteDisabledReason || undefined"
        @click="$emit('review')"
      >
        <Trash2 class="size-4" aria-hidden="true" />
        {{ deleteLoading && !allowed ? 'Löschen wird geprüft …' : 'Durchführung löschen' }}
      </Button>
      <span v-if="!allowed && deleteDisabledReason" class="text-xs text-muted-foreground">
        {{ deleteDisabledReason }}
      </span>
    </template>
  </div>
</template>
