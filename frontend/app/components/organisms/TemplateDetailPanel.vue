<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import { computed, ref } from 'vue'
import TemplateReview from '~/components/organisms/TemplateReview.vue'
import { budgetUnits } from '~/lib/course-planning'
import { formatCurrencyDe } from '~/lib/format-cache'
import type { CourseTemplate } from '~/lib/template-library'
import type { TemplatePlan } from '~/lib/template-removal'

const props = withDefaults(
  defineProps<{
    selected: CourseTemplate
    showActions: boolean
    canPlan?: boolean
    ownerName?: string
    budget?: { amount: number; currency: string; rate_unit?: string } | null
    reviewing: boolean
    removable: boolean
    saving: boolean
    duplicating?: boolean
    checking: boolean
    plan?: TemplatePlan
    linked: { id: string }[]
    reviewError: string
  }>(),
  {
    canPlan: false,
    ownerName: '',
    budget: null,
    duplicating: false,
  },
)

const acknowledged = defineModel<boolean>('acknowledged', { required: true })
const confirmation = defineModel<string>('confirmation', { required: true })

const emit = defineEmits<{
  edit: []
  duplicate: [row: CourseTemplate]
  plan: [mode: 'single' | 'series']
  exportJson: [row: CourseTemplate]
  openCourses: [row: CourseTemplate]
  confirm: []
  cancelReview: []
  preview: [row: CourseTemplate]
}>()

const copied = ref(false)
async function copyTemplateLink() {
  const origin = typeof window !== 'undefined' ? window.location.origin : ''
  const target = origin ? `${origin}/templates?template=${props.selected.id}` : props.selected.id
  try {
    await navigator.clipboard.writeText(target)
    copied.value = true
    setTimeout(() => {
      copied.value = false
    }, 2000)
  } catch {
    copied.value = false
  }
}

function onSecondaryAction(key: string) {
  if (key === 'edit') emit('edit')
  else if (key === 'duplicate') emit('duplicate', props.selected)
  else if (key === 'export') emit('exportJson', props.selected)
  else if (key === 'courses') emit('openCourses', props.selected)
  else if (key === 'copy') void copyTemplateLink()
  else if (key === 'delete') emit('preview', props.selected)
}

const canPrimaryPlan = computed(() =>
  Boolean(props.canPlan && props.showActions && !props.selected.archived_at),
)
const secondaryItems = computed<DropdownMenuItem[][]>(() => {
  const primary: DropdownMenuItem[] = []
  if (props.showActions && canPrimaryPlan.value) {
    primary.push({
      label: 'Vorlage bearbeiten',
      icon: 'i-lucide-pencil',
      disabled: props.saving,
      onSelect: () => onSecondaryAction('edit'),
    })
  }
  if (props.showActions && !props.reviewing) {
    primary.push({
      label: props.duplicating ? 'Wird dupliziert …' : 'Duplizieren',
      icon: 'i-lucide-copy',
      disabled: props.saving || props.duplicating,
      onSelect: () => onSecondaryAction('duplicate'),
    })
  }
  if (props.showActions) {
    primary.push({
      label: 'JSON exportieren',
      icon: 'i-lucide-file-json',
      onSelect: () => onSecondaryAction('export'),
    })
  }
  if (!props.selected.archived_at && canPrimaryPlan.value) {
    primary.push({
      label: 'Kurse dieser Vorlage',
      icon: 'i-lucide-calendar-plus',
      onSelect: () => onSecondaryAction('courses'),
    })
  }
  primary.push({
    label: copied.value ? 'Link kopiert' : 'Link kopieren',
    icon: copied.value ? 'i-lucide-check' : 'i-lucide-link-2',
    onSelect: () => onSecondaryAction('copy'),
  })
  const groups: DropdownMenuItem[][] = [[{ type: 'label', label: 'Weitere Aktionen' }], primary]
  if (props.removable && !props.reviewing) {
    groups.push([
      {
        label: 'Vorlage löschen',
        icon: 'i-lucide-trash-2',
        color: 'error',
        disabled: props.saving,
        onSelect: () => onSecondaryAction('delete'),
      },
    ])
  }
  return groups
})

const budgetText = computed(() => {
  if (!props.budget) return ''
  const unit = budgetUnits.find((item) => item.value === (props.budget?.rate_unit ?? 'fixed_total'))?.label
  const formatted = formatCurrencyDe(props.budget.amount, props.budget.currency)
  return unit ? `${formatted} · ${unit}` : formatted
})
</script>

<template>
  <div class="flex flex-wrap items-center gap-2">
    <template v-if="canPrimaryPlan">
      <UButton
        color="primary"
        variant="solid"
        class="rounded-full"
        :disabled="saving"
        @click="emit('plan', 'single')"
        >Durchführung planen</UButton
      >
      <UButton
        color="primary"
        variant="subtle"
        size="sm"
        class="rounded-full"
        :disabled="saving"
        @click="emit('plan', 'series')"
      >
        Kursserie planen
      </UButton>
    </template>
    <UButton
      v-else-if="showActions"
      color="neutral"
      variant="outline"
      class="rounded-full"
      icon="i-lucide-pencil"
      :disabled="saving"
      @click="emit('edit')"
    >
      Vorlage bearbeiten
    </UButton>
    <UButton
      v-else-if="!selected.archived_at"
      color="neutral"
      variant="outline"
      class="rounded-full"
      icon="i-lucide-calendar-plus"
      :to="{ path: '/courses', query: { template: selected.id } }"
    >
      Durchführung / Termine planen
    </UButton>
    <UDropdownMenu
      v-if="secondaryItems.length"
      :items="secondaryItems"
      :content="{ align: 'start', sideOffset: 6 }"
    >
      <UButton
        type="button"
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        icon="i-lucide-more-horizontal"
        :disabled="saving"
      >
        Aktionen
      </UButton>
    </UDropdownMenu>
  </div>
  <dl
    v-if="selected.owner_organisation_id || budgetText"
    class="grid gap-3 rounded-xl border border-hairline/80 bg-surface-muted/40 p-4 text-sm sm:grid-cols-2"
  >
    <div class="flex items-start gap-2">
      <UIcon
        name="i-lucide-building-2"
        class="mt-0.5 size-4 shrink-0 text-muted-foreground"
        aria-hidden="true"
      />
      <div>
        <dt class="font-display text-xs font-semibold tracking-[0.12em] text-muted-foreground uppercase">
          Eigentümer
        </dt>
        <dd class="font-medium wrap-anywhere">
          {{ selected.owner_organisation_id ? ownerName || 'Unternehmen' : 'Plattform' }}
        </dd>
      </div>
    </div>
    <div v-if="budgetText" class="flex items-start gap-2">
      <UIcon
        name="i-lucide-receipt-text"
        class="mt-0.5 size-4 shrink-0 text-muted-foreground"
        aria-hidden="true"
      />
      <div>
        <dt class="font-display text-xs font-semibold tracking-[0.12em] text-muted-foreground uppercase">
          Planungsbudget
        </dt>
        <dd class="font-medium tabular-nums">{{ budgetText }}</dd>
      </div>
    </div>
  </dl>
  <TemplateReview
    v-if="reviewing"
    v-model:acknowledged="acknowledged"
    v-model:confirmation="confirmation"
    :plan="plan"
    :linked="linked"
    :busy="checking"
    :failure="reviewError"
    @confirm="emit('confirm')"
    @cancel="emit('cancelReview')"
    @retry="emit('preview', selected)"
  />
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
