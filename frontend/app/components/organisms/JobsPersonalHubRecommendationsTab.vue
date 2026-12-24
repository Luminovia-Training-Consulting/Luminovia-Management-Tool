<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { RecommendedJob } from '~/lib/job-insights'
import type { JobError } from '~/lib/jobs'
import { portalCardClass, toneAt } from '~/lib/tones'

type RecFilter = 'all' | 'fav-topic' | 'fav-customer' | 'topic-match'
type RecSort = 'relevance' | 'date-asc' | 'date-desc' | 'title-asc'

const recSortItems: Array<{ label: string; value: RecSort }> = [
  { label: 'Relevanz', value: 'relevance' },
  { label: 'Beginn (bald zuerst)', value: 'date-asc' },
  { label: 'Beginn (später zuerst)', value: 'date-desc' },
  { label: 'Titel (A–Z)', value: 'title-asc' },
]

const recFilterPills: ReadonlyArray<{ key: RecFilter; label: string }> = [
  { key: 'all', label: 'Alle' },
  { key: 'fav-topic', label: 'Lieblingsthema' },
  { key: 'fav-customer', label: 'Lieblingsunternehmen' },
  { key: 'topic-match', label: 'Themen-Treffer' },
]

defineProps<{
  recommendations: RecommendedJob[]
  filteredRecommendations: RecommendedJob[]
  loaded: boolean
  loading: boolean
  error?: JobError
  hasActiveFilters: boolean
  formatStart: (value: string, timeZone?: string) => string
}>()

const search = defineModel<string>('search', { required: true })
const filter = defineModel<RecFilter>('filter', { required: true })
const sort = defineModel<RecSort>('sort', { required: true })

const emit = defineEmits<{
  select: [id: string]
  exportCsv: []
  refresh: []
  resetFilters: []
}>()

function onSortChange(next: unknown) {
  if (next === 'relevance' || next === 'date-asc' || next === 'date-desc' || next === 'title-asc') {
    sort.value = next
  }
}
</script>

<template>
  <div class="grid min-w-0 gap-3 pt-1">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <p class="text-sm text-muted-foreground">
        Passende offene Aufträge sortiert nach Themen-Treffern und deinen Favoriten.
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          v-if="filteredRecommendations.length"
          color="neutral"
          variant="outline"
          size="sm"
          icon="i-lucide-download"
          class="rounded-full"
          @click="emit('exportCsv')"
        >
          CSV-Export
        </UButton>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          :disabled="loading"
          @click="emit('refresh')"
        >
          Aktualisieren
        </UButton>
      </div>
    </div>

    <div
      v-if="recommendations.length"
      class="grid min-w-0 gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center"
    >
      <SearchField
        v-model="search"
        label="Empfehlungen durchsuchen"
        placeholder="Titel oder Unternehmen suchen …"
      />
      <USelect
        :model-value="sort"
        :items="recSortItems"
        value-key="value"
        label-key="label"
        class="w-full sm:w-auto sm:min-w-44"
        aria-label="Empfehlungen sortieren"
        @update:model-value="onSortChange"
      />
    </div>
    <div v-if="recommendations.length" class="flex flex-wrap items-center gap-2">
      <UButton
        v-for="pill in recFilterPills"
        :key="pill.key"
        type="button"
        :color="filter === pill.key ? 'primary' : 'neutral'"
        :variant="filter === pill.key ? 'solid' : 'outline'"
        size="sm"
        class="h-7 rounded-full px-3 text-xs"
        @click="filter = pill.key"
      >
        {{ pill.label }}
      </UButton>
      <UButton
        v-if="hasActiveFilters"
        type="button"
        color="neutral"
        variant="ghost"
        size="sm"
        trailing-icon="i-lucide-x"
        class="h-7 gap-1 rounded-full px-2.5 text-xs"
        @click="emit('resetFilters')"
      >
        Filter zurücksetzen
      </UButton>
    </div>

    <AsyncState v-if="loading && !loaded" state="loading" />
    <AsyncState v-else-if="error" :state="error" @retry="emit('refresh')" />
    <UEmpty
      v-else-if="!recommendations.length"
      icon="i-lucide-sparkles"
      title="Keine passenden Empfehlungen"
      description="Sobald offene Aufträge ohne Terminkonflikt zu deinen Themen oder Favoriten passen, erscheinen sie hier."
    />
    <UEmpty
      v-else-if="!filteredRecommendations.length"
      icon="i-lucide-sparkles"
      title="Keine passenden Treffer"
      description="Passe Suche oder Filter an, um weitere Empfehlungen anzuzeigen."
    />
    <ul v-else class="grid min-w-0 gap-3">
      <li v-for="(job, index) in filteredRecommendations" :key="job.id">
        <UCard
          :class="[portalCardClass({ accent: toneAt(index) }), 'rounded-2xl']"
          :ui="{ body: 'grid gap-3 p-4 sm:p-4' }"
        >
          <div class="flex flex-wrap items-start justify-between gap-3">
            <div class="grid min-w-0 gap-1">
              <h3 class="font-display text-base font-semibold tracking-tight wrap-anywhere">
                {{ job.title }}
              </h3>
              <div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
                <span v-if="job.customer" class="inline-flex items-center gap-1.5 wrap-anywhere">
                  <UIcon name="i-lucide-building-2" class="size-3.5 shrink-0" aria-hidden="true" />
                  {{ job.customer }}
                </span>
                <span class="inline-flex items-center gap-1.5 tabular-nums">
                  <UIcon name="i-lucide-clock" class="size-3.5 shrink-0" aria-hidden="true" />
                  {{ formatStart(job.starts_at, job.time_zone) }}
                </span>
              </div>
            </div>
            <UButton
              color="primary"
              variant="solid"
              size="sm"
              trailing-icon="i-lucide-arrow-up-right"
              class="rounded-full"
              @click="emit('select', job.id)"
            >
              Auftrag ansehen
            </UButton>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <UBadge v-if="job.topic_matches > 0" color="info" variant="subtle" icon="i-lucide-tag">
              {{ job.topic_matches }} Themen-Treffer
            </UBadge>
            <UBadge v-if="job.favourite_topic" color="success" variant="subtle" icon="i-lucide-star">
              Lieblingsthema
            </UBadge>
            <UBadge v-if="job.favourite_customer" color="warning" variant="subtle" icon="i-lucide-building-2">
              Lieblingsunternehmen
            </UBadge>
          </div>
        </UCard>
      </li>
    </ul>
  </div>
</template>
