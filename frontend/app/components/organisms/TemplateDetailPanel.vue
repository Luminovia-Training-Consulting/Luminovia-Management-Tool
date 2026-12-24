<script setup lang="ts">
import {
  Building2,
  CalendarPlus,
  Check,
  Copy,
  FileJson,
  Link2,
  MoreHorizontal,
  Pencil,
  ReceiptText,
  Trash2,
} from 'lucide-vue-next'
import { computed, ref } from 'vue'
import { budgetUnits } from '~/lib/course-planning'
import { formatCurrencyDe } from '~/lib/format-cache'
import type { CourseTemplate } from '~/lib/template-library'
import type { TemplatePlan } from '~/lib/template-removal'
import TemplateReview from '~/components/organisms/TemplateReview.vue'
import Button from '~/components/ui/Button.vue'
import DropdownMenu, { type MenuActionItem } from '~/components/ui/DropdownMenu.vue'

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

const canPrimaryPlan = computed(() =>
  Boolean(props.canPlan && props.showActions && !props.selected.archived_at),
)
const secondaryItems = computed<MenuActionItem[]>(() => {
  const items: MenuActionItem[] = []
  if (props.showActions && canPrimaryPlan.value) {
    items.push({ key: 'edit', label: 'Vorlage bearbeiten', icon: Pencil, disabled: props.saving })
  }
  if (props.showActions && !props.reviewing) {
    items.push({
      key: 'duplicate',
      label: props.duplicating ? 'Wird dupliziert …' : 'Duplizieren',
      icon: Copy,
      disabled: props.saving || props.duplicating,
    })
  }
  if (props.showActions) {
    items.push({ key: 'export', label: 'JSON exportieren', icon: FileJson })
  }
  if (!props.selected.archived_at && canPrimaryPlan.value) {
    items.push({ key: 'courses', label: 'Kurse dieser Vorlage', icon: CalendarPlus })
  }
  items.push({
    key: 'copy',
    label: copied.value ? 'Link kopiert' : 'Link kopieren',
    icon: copied.value ? Check : Link2,
  })
  if (props.removable && !props.reviewing) {
    items.push({
      key: 'delete',
      label: 'Vorlage löschen',
      icon: Trash2,
      destructive: true,
      disabled: props.saving,
      separatorBefore: items.length > 0,
    })
  }
  return items
})

function onSecondaryAction(key: string) {
  if (key === 'edit') emit('edit')
  else if (key === 'duplicate') emit('duplicate', props.selected)
  else if (key === 'export') emit('exportJson', props.selected)
  else if (key === 'courses') emit('openCourses', props.selected)
  else if (key === 'copy') void copyTemplateLink()
  else if (key === 'delete') emit('preview', props.selected)
}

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
      <Button shape="pill" :disabled="saving" @click="emit('plan', 'single')">Durchführung planen</Button>
      <Button variant="tinted" size="sm" shape="pill" :disabled="saving" @click="emit('plan', 'series')">
        Kursserie planen
      </Button>
    </template>
    <Button v-else-if="showActions" variant="outline" shape="pill" :disabled="saving" @click="emit('edit')">
      <Pencil class="size-4" aria-hidden="true" />
      Vorlage bearbeiten
    </Button>
    <Button v-else-if="!selected.archived_at" variant="outline" shape="pill" as-child>
      <NuxtLink :to="{ path: '/courses', query: { template: selected.id } }">
        <CalendarPlus class="size-4" aria-hidden="true" />
        Durchführung / Termine planen
      </NuxtLink>
    </Button>
    <DropdownMenu
      v-if="secondaryItems.length"
      :items="secondaryItems"
      align="start"
      label="Weitere Aktionen"
      @select="onSecondaryAction"
    >
      <template #trigger>
        <Button type="button" variant="outline" size="sm" shape="pill" :disabled="saving">
          <MoreHorizontal class="size-4" aria-hidden="true" />
          Aktionen
        </Button>
      </template>
    </DropdownMenu>
  </div>
  <dl
    v-if="selected.owner_organisation_id || budgetText"
    class="grid gap-3 rounded-xl border border-hairline/80 bg-surface-muted/40 p-4 text-sm sm:grid-cols-2"
  >
    <div class="flex items-start gap-2">
      <Building2 class="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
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
      <ReceiptText class="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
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
