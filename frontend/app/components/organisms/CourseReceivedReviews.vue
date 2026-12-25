<script setup lang="ts">
import { computed } from 'vue'
import ExportButton from '~/components/atoms/ExportButton.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type {
  ReceivedReview,
  ReceivedReviewFilter,
  ReceivedReviewSort,
} from '~/composables/courses/useCourseReceivedReviews'
import { formatDateDe } from '~/lib/format-cache'
import { fromSelectValue, selectItem, toSelectValue, type PortalSelectItem } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'

const props = defineProps<{
  reviews?: ReceivedReview[]
  filteredReviews: ReceivedReview[]
  loading: boolean
  exporting: boolean
  error?: 'denied' | 'unavailable'
}>()

const search = defineModel<string>('search', { required: true })
const filter = defineModel<ReceivedReviewFilter>('filter', { required: true })
const sort = defineModel<ReceivedReviewSort>('sort', { required: true })

const emit = defineEmits<{
  retry: []
  exportCsv: []
}>()

const sortItems: PortalSelectItem[] = [
  selectItem('Datum: Neueste zuerst', 'date_desc'),
  selectItem('Datum: Älteste zuerst', 'date_asc'),
  selectItem('Kurs: A–Z', 'title_asc'),
  selectItem('Bewertung: Höchste zuerst', 'rating_desc'),
  selectItem('Bewertung: Niedrigste zuerst', 'rating_asc'),
]

const filterPills: { value: ReceivedReviewFilter; label: string }[] = [
  { value: 'all', label: 'Alle' },
  { value: 'visible', label: 'Sichtbar' },
  { value: 'hidden', label: 'Ausgeblendet' },
]

const kpis = computed(() => {
  const rows = props.reviews ?? []
  const count = rows.length
  const hidden = rows.filter((row) => row.hidden).length
  const sum = rows.reduce((total, row) => total + row.rating, 0)
  const average = count > 0 ? (sum / count).toFixed(1).replace('.', ',') : null
  const buckets = [5, 4, 3, 2, 1].map((stars) => ({
    stars,
    count: rows.filter((row) => row.rating === stars).length,
  }))
  return { count, hidden, average, buckets }
})

const hasFilters = computed(
  () => Boolean(search.value.trim()) || filter.value !== 'all' || sort.value !== 'date_desc',
)

function resetFilters() {
  search.value = ''
  filter.value = 'all'
  sort.value = 'date_desc'
}

function onSortChange(next: unknown) {
  const normalized = fromSelectValue(next)
  if (
    normalized === 'date_desc' ||
    normalized === 'date_asc' ||
    normalized === 'title_asc' ||
    normalized === 'rating_desc' ||
    normalized === 'rating_asc'
  ) {
    sort.value = normalized
  }
}
</script>

<template>
  <div class="grid gap-6">
    <AsyncState v-if="loading && !reviews" state="loading" variant="cards" />
    <AsyncState v-else-if="error" :state="error" @retry="emit('retry')" />
    <AsyncState
      v-else-if="!reviews?.length"
      state="empty"
      message="Noch keine Bewertungen für deine Kurse vorhanden."
    />
    <template v-else>
      <UCard :class="portalCardClass({ accent: 'peach' })" :ui="{ body: 'grid gap-3 p-4' }">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-2">
            <UBadge v-if="kpis.average" color="info" variant="subtle" class="tabular-nums">
              Ø {{ kpis.average }} / 5
            </UBadge>
            <UBadge color="neutral" variant="outline" class="tabular-nums">
              {{ kpis.count }} Bewertung{{ kpis.count === 1 ? '' : 'en' }}
            </UBadge>
            <UBadge v-if="kpis.hidden" color="error" variant="subtle" class="tabular-nums">
              Ausgeblendet: {{ kpis.hidden }}
            </UBadge>
          </div>
          <div class="flex flex-wrap items-center gap-3">
            <div class="flex flex-wrap items-center gap-2 text-xs text-muted tabular-nums">
              <span v-for="bucket in kpis.buckets" :key="bucket.stars">
                {{ bucket.stars }}★: {{ bucket.count }}
              </span>
            </div>
            <ExportButton
              format="csv"
              :disabled="!filteredReviews.length || exporting"
              @click="emit('exportCsv')"
            >
              CSV
            </ExportButton>
          </div>
        </div>
        <div class="grid gap-2 sm:grid-cols-[1fr_14rem]">
          <SearchField
            v-model="search"
            label="Erhaltene Bewertungen suchen"
            placeholder="Kurs, Kommentar oder Person"
            maxlength="120"
          />
          <USelect
            :model-value="toSelectValue(sort)"
            :items="sortItems"
            value-key="value"
            label-key="label"
            aria-label="Erhaltene Bewertungen sortieren"
            class="w-full"
            @update:model-value="onSortChange"
          />
        </div>
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap gap-1.5" role="group" aria-label="Sichtbarkeit filtern">
            <UButton
              v-for="pill in filterPills"
              :key="pill.value"
              type="button"
              size="sm"
              class="rounded-full"
              :color="filter === pill.value ? 'primary' : 'neutral'"
              :variant="filter === pill.value ? 'solid' : 'outline'"
              :aria-pressed="filter === pill.value"
              @click="filter = pill.value"
            >
              {{ pill.label }}
            </UButton>
          </div>
          <UButton
            v-if="hasFilters"
            type="button"
            size="sm"
            color="neutral"
            variant="ghost"
            class="rounded-full"
            @click="resetFilters"
          >
            Filter zurücksetzen
          </UButton>
        </div>
      </UCard>
      <div v-if="!filteredReviews.length" class="grid justify-items-center gap-2">
        <AsyncState state="empty" message="Keine erhaltenen Bewertungen entsprechen den aktuellen Filtern." />
        <UButton
          type="button"
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          @click="resetFilters"
        >
          Filter zurücksetzen
        </UButton>
      </div>
      <div v-else class="grid gap-4 lg:grid-cols-2">
        <UCard
          v-for="item in filteredReviews"
          :key="item.id"
          :class="[portalCardClass({ accent: 'pink' }), 'min-w-0']"
          :ui="{ body: 'grid min-w-0 content-start gap-2 p-5 text-sm' }"
        >
          <header class="flex flex-wrap items-start justify-between gap-2">
            <div class="min-w-0 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <UButton
                  v-if="item.course_run_id"
                  :to="`/courses?run=${encodeURIComponent(item.course_run_id)}&view=course`"
                  color="neutral"
                  variant="link"
                  trailing-icon="i-lucide-arrow-up-right"
                  class="h-auto p-0 text-left font-display font-semibold wrap-anywhere"
                >
                  {{ item.course_title || 'Kursbewertung' }}
                </UButton>
                <h3 v-else class="font-display font-semibold wrap-anywhere">
                  {{ item.course_title || 'Kursbewertung' }}
                </h3>
                <UBadge v-if="item.hidden" color="error" variant="subtle" icon="i-lucide-eye-off">
                  Ausgeblendet
                </UBadge>
              </div>
              <p v-if="item.created_at" class="text-xs text-muted tabular-nums">
                {{ formatDateDe(item.created_at) }} · {{ item.reviewer_label }}
              </p>
            </div>
            <div class="inline-flex items-center gap-0.5" :aria-label="`${item.rating} von 5 Sternen`">
              <UIcon
                v-for="n in 5"
                :key="n"
                name="i-lucide-star"
                class="size-4"
                :class="n <= item.rating ? 'text-warning' : 'text-muted/40'"
                aria-hidden="true"
              />
            </div>
          </header>
          <p v-if="item.hidden && item.moderation_reason" class="text-xs text-danger wrap-anywhere">
            Grund: {{ item.moderation_reason }}
          </p>
          <p v-if="item.comment" class="whitespace-pre-line wrap-anywhere">{{ item.comment }}</p>
          <p v-else class="text-xs text-muted">Kein Kommentar hinterlassen.</p>
        </UCard>
      </div>
    </template>
  </div>
</template>
