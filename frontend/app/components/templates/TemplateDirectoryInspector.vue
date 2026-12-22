<script setup lang="ts">
import { useRouter } from '#app'
import { defineAsyncComponent } from 'vue'
const CoursePlanner = defineAsyncComponent(() => import('./CoursePlanner.vue'))
const TemplateEditor = defineAsyncComponent(() => import('./TemplateEditor.vue'))
import { templateName, type CourseTemplate } from '~/lib/template-library'
import type { TemplatePlan } from '~/lib/template-removal'
import DetailInspector from '~/components/organisms/DetailInspector.vue'
import TemplateDetailPanel from '~/components/organisms/TemplateDetailPanel.vue'
import Badge from '~/components/ui/Badge.vue'

defineProps<{
  selected?: CourseTemplate
  showActions: boolean
  reviewing: boolean
  removable: boolean
  saving: boolean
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
  saved: []
}>()

const router = useRouter()

function planned(ids: string[]) {
  editor.value = undefined
  void router.push({ path: '/courses', query: { run: ids[0], view: 'course' } })
}
</script>

<template>
  <DetailInspector
    :open="!!selected && !editor"
    :title="selected ? templateName(selected) : 'Vorlage'"
    @update:open="!$event && $emit('deselect')"
  >
    <template v-if="selected" #metadata>
      <Badge variant="secondary">{{ selected.archived_at ? 'Archiviert' : 'Aktiv' }}</Badge>
      <Badge variant="outline">{{ selected.exam_required ? 'Mit Prüfung' : 'Ohne Prüfung' }}</Badge>
    </template>
    <TemplateDetailPanel
      v-if="selected"
      v-model:acknowledged="acknowledged"
      v-model:confirmation="confirmation"
      :selected="selected"
      :show-actions="showActions"
      :reviewing="reviewing"
      :removable="removable"
      :saving="saving"
      :checking="checking"
      :plan="plan"
      :linked="linked"
      :review-error="reviewError"
      @edit="editor = 'edit'"
      @plan="editor = $event"
      @confirm="$emit('confirm')"
      @cancel-review="$emit('cancelReview')"
      @preview="$emit('preview', $event)"
    />
  </DetailInspector>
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
