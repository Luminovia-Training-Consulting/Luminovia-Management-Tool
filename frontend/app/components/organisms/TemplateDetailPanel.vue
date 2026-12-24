<script setup lang="ts">
import { Building2, CalendarPlus, Check, Copy, FileJson, Link2, ReceiptText, Trash2 } from 'lucide-vue-next'
import { computed, ref } from 'vue'
import { budgetUnits } from '~/lib/course-planning'
import { formatCurrencyDe } from '~/lib/format-cache'
import type { CourseTemplate } from '~/lib/template-library'
import type { TemplatePlan } from '~/lib/template-removal'
import TemplateReview from '~/components/organisms/TemplateReview.vue'
import Button from '~/components/ui/Button.vue'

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

defineEmits<{
  edit: []
  duplicate: [row: CourseTemplate]
  plan: [mode: 'single' | 'series']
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

const budgetText = computed(() => {
  if (!props.budget) return ''
  const unit = budgetUnits.find((item) => item.value === (props.budget?.rate_unit ?? 'fixed_total'))?.label
  const formatted = formatCurrencyDe(props.budget.amount, props.budget.currency)
  return unit ? `${formatted} · ${unit}` : formatted
})
</script>

<template>
  <div class="flex flex-wrap gap-2">
    <Button v-if="showActions" variant="outline" shape="pill" :disabled="saving" @click="$emit('edit')"
      >Vorlage bearbeiten</Button
    >
    <Button
      v-if="showActions && !reviewing"
      variant="outline"
      shape="pill"
      :disabled="saving || duplicating"
      @click="$emit('duplicate', selected)"
    >
      <Copy class="size-4" aria-hidden="true" />
      {{ duplicating ? 'Wird dupliziert …' : 'Duplizieren' }}
    </Button>
    <Button v-if="showActions" variant="outline" shape="pill" as-child>
      <NuxtLink :to="{ path: '/courses/exchange', query: { template: selected.id } }">
        <FileJson class="size-4" aria-hidden="true" />
        JSON exportieren
      </NuxtLink>
    </Button>
    <template v-if="canPlan && showActions && !selected.archived_at">
      <Button shape="pill" :disabled="saving" @click="$emit('plan', 'single')">Durchführung planen</Button>
      <Button variant="tinted" shape="pill" :disabled="saving" @click="$emit('plan', 'series')">
        Kursserie planen
      </Button>
    </template>
    <Button v-if="!selected.archived_at && !(canPlan && showActions)" variant="outline" shape="pill" as-child>
      <NuxtLink :to="{ path: '/courses', query: { template: selected.id } }">
        <CalendarPlus class="size-4" aria-hidden="true" />
        Durchführung / Termine planen
      </NuxtLink>
    </Button>
    <Button v-else-if="!selected.archived_at" variant="ghost" shape="pill" as-child>
      <NuxtLink :to="{ path: '/courses', query: { template: selected.id } }">
        <CalendarPlus class="size-4" aria-hidden="true" />
        Kurse dieser Vorlage
      </NuxtLink>
    </Button>
    <Button type="button" variant="ghost" shape="pill" @click="copyTemplateLink">
      <Check v-if="copied" class="size-4" aria-hidden="true" />
      <Link2 v-else class="size-4" aria-hidden="true" />
      {{ copied ? 'Kopiert' : 'Link kopieren' }}
    </Button>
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
