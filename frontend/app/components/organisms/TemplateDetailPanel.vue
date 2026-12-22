<script setup lang="ts">
import { Trash2 } from 'lucide-vue-next'
import type { CourseTemplate } from '~/lib/template-library'
import type { TemplatePlan } from '~/lib/template-removal'
import TemplateReview from '~/components/organisms/TemplateReview.vue'
import Button from '~/components/ui/Button.vue'

defineProps<{
  selected: CourseTemplate
  showActions: boolean
  reviewing: boolean
  removable: boolean
  saving: boolean
  checking: boolean
  plan?: TemplatePlan
  linked: { id: string }[]
  reviewError: string
}>()

const acknowledged = defineModel<boolean>('acknowledged', { required: true })
const confirmation = defineModel<string>('confirmation', { required: true })

defineEmits<{
  edit: []
  plan: [mode: 'single' | 'series']
  confirm: []
  cancelReview: []
  preview: [row: CourseTemplate]
}>()
</script>

<template>
  <div v-if="showActions" class="flex flex-wrap gap-2">
    <Button variant="outline" shape="pill" :disabled="saving" @click="$emit('edit')"
      >Vorlage bearbeiten</Button
    >
    <template v-if="!selected.archived_at">
      <Button shape="pill" :disabled="saving" @click="$emit('plan', 'single')">Durchführung planen</Button>
      <Button variant="tinted" shape="pill" :disabled="saving" @click="$emit('plan', 'series')">
        Kursserie planen
      </Button>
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
    @confirm="$emit('confirm')"
    @cancel="$emit('cancelReview')"
    @retry="$emit('preview', selected)"
  />
  <Button
    v-else-if="removable"
    variant="outline"
    shape="pill"
    class="text-danger hover:border-danger/60 hover:bg-danger/10"
    :disabled="saving"
    @click="$emit('preview', selected)"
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
      class="rounded-xl border border-hairline/80 bg-surface-muted/40 p-4"
    >
      <dt class="mb-1.5 font-display text-xs font-semibold tracking-[0.12em] text-muted-foreground uppercase">
        {{ label }}
      </dt>
      <dd class="leading-relaxed whitespace-pre-line wrap-anywhere">{{ value || 'Keine Angabe' }}</dd>
    </div>
  </dl>
</template>
