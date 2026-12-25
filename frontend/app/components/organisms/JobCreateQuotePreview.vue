<script setup lang="ts">
import { computed } from 'vue'
import type { JobQuotePreview } from '~/lib/job-create'

const props = defineProps<{
  preview: JobQuotePreview
}>()

const moneyFormatter = computed(() => {
  try {
    return new Intl.NumberFormat('de-DE', {
      style: 'currency',
      currency: props.preview.currency,
      minimumFractionDigits: 2,
      maximumFractionDigits: 2,
    })
  } catch {
    return new Intl.NumberFormat('de-DE', {
      minimumFractionDigits: 2,
      maximumFractionDigits: 2,
    })
  }
})

function formatAmount(value: number | null): string {
  if (value === null) return '—'
  return moneyFormatter.value.format(value)
}
</script>

<template>
  <UCard
    variant="subtle"
    class="rounded-xl border border-hairline bg-elevated"
    :ui="{ body: 'grid gap-3 p-3.5 text-xs' }"
    aria-label="Kalkulationsvorschau"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2 font-medium text-default">
        <UIcon name="i-lucide-calculator" class="size-4 text-muted" />
        <span>Kalkulationsvorschau</span>
      </div>
      <div class="flex flex-wrap items-center gap-1.5">
        <UBadge :color="preview.grossMode ? 'info' : 'neutral'" variant="subtle" size="sm">
          {{ preview.grossMode ? 'Brutto / Provision' : 'Netto' }}
        </UBadge>
        <UBadge v-if="preview.unitCountLabel" color="neutral" variant="soft" size="sm">
          {{ preview.unitCountLabel }}
        </UBadge>
      </div>
    </div>

    <div class="grid gap-2 sm:grid-cols-3">
      <div class="rounded-lg border border-hairline bg-default p-2.5">
        <p class="text-muted">{{ preview.grossMode ? 'Kundenpreis (Basis)' : 'Honorar (Basis)' }}</p>
        <p class="mt-0.5 text-sm font-semibold text-default tabular-nums">
          {{ formatAmount(preview.baseTotal) }}
        </p>
      </div>
      <div v-if="preview.grossMode" class="rounded-lg border border-hairline bg-default p-2.5">
        <p class="text-muted">Lehrkraft (Richtwert)</p>
        <p class="mt-0.5 text-sm font-semibold text-default tabular-nums">
          {{ formatAmount(preview.estimatedLecturer) }}
        </p>
      </div>
      <div v-if="preview.grossMode" class="rounded-lg border border-hairline bg-default p-2.5">
        <p class="text-muted">Plattformanteil</p>
        <p class="mt-0.5 text-sm font-semibold text-default tabular-nums">
          {{ formatAmount(preview.estimatedPlatform) }}
        </p>
      </div>
    </div>

    <p v-if="preview.shareHint" class="text-muted">
      {{ preview.shareHint }}
    </p>

    <div v-if="preview.presetComponents.length" class="grid gap-1.5 border-t border-hairline pt-2.5">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="font-medium text-default"> Zusatzbausteine aus „{{ preview.presetName }}“ </span>
        <span v-if="preview.presetUnitMinutes" class="text-muted tabular-nums">
          1 UE = {{ preview.presetUnitMinutes }} Min.
        </span>
      </div>
      <ul class="grid gap-1">
        <li
          v-for="(item, index) in preview.presetComponents"
          :key="index"
          class="flex flex-wrap items-center justify-between gap-2 rounded-md border border-hairline/70 bg-default px-2.5 py-1.5"
        >
          <span class="min-w-0 font-medium text-default">
            {{ item.label }}
            <span class="font-normal text-muted"> · {{ item.basisLabel }} · {{ item.treatmentLabel }} </span>
          </span>
          <span class="shrink-0 text-default tabular-nums"> {{ item.rate }} {{ preview.currency }} </span>
        </li>
      </ul>
      <p class="text-muted">
        Richtwert: Exakte Endsummen inkl. Pausen und Mengen werden serverseitig beim Anlegen berechnet.
      </p>
    </div>
  </UCard>
</template>
