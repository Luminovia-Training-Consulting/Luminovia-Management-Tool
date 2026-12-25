<script setup lang="ts">
import { computed } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { formatDateTimeDe } from '~/lib/format-cache'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
import { portalCardClass } from '~/lib/tones'
import {
  wikiCategoryLabel,
  wikiStatusMeta,
  type WikiCategory,
  type WikiLocale,
  type WikiPageSummary,
} from '~/lib/wiki'
import type { WikiStatusFilter } from '~/composables/useWikiWorkspace'

const props = defineProps<{
  pages: readonly WikiPageSummary[]
  categories: readonly WikiCategory[]
  selectedId: string
  canPublish: boolean
  includeArchived: boolean
  appLocale: 'de' | 'en'
  busy?: boolean
}>()

const search = defineModel<string>('search', { required: true })
const categoryFilter = defineModel<string>('categoryFilter', { required: true })
const localeFilter = defineModel<WikiLocale | ''>('localeFilter', { required: true })
const statusFilter = defineModel<WikiStatusFilter>('statusFilter', { required: true })

const emit = defineEmits<{
  filter: []
  select: [id: string]
  create: []
  'toggle-archived': []
}>()

const categoryItems = computed(() => [
  selectItem('Alle Kategorien', ''),
  ...props.categories.map((cat) =>
    selectItem(`${wikiCategoryLabel(cat, props.appLocale)}${cat.archived ? ' · Archiv' : ''}`, cat.id),
  ),
])

const localeItems = [
  selectItem('Alle Sprachen', ''),
  selectItem('Deutsch (DE)', 'de'),
  selectItem('English (EN)', 'en'),
]

const statusTabs = computed(() => {
  const items: Array<{ label: string; value: WikiStatusFilter }> = [
    { label: 'Alle', value: 'all' },
    { label: 'Veröffentlicht', value: 'published' },
    { label: 'Entwurf', value: 'draft' },
  ]
  if (props.canPublish && props.includeArchived) {
    items.push({ label: 'Archiviert', value: 'archived' })
  }
  return items
})

function onLocaleChange(value: unknown) {
  const next = fromSelectValue(value)
  localeFilter.value = next === 'de' || next === 'en' ? next : ''
  emit('filter')
}

function onCategoryChange(value: unknown) {
  categoryFilter.value = fromSelectValue(value)
  emit('filter')
}

function onStatusTab(value: string | number) {
  if (value === 'all' || value === 'published' || value === 'draft' || value === 'archived') {
    statusFilter.value = value
  }
}
</script>

<template>
  <UCard :class="[portalCardClass({ accent: 'blue' }), 'rounded-2xl']" :ui="{ body: 'space-y-4 p-4' }">
    <form class="space-y-3" role="search" @submit.prevent="emit('filter')">
      <SearchField
        v-model="search"
        label="Wikiseiten durchsuchen"
        placeholder="Titel oder Inhalt suchen …"
        maxlength="200"
      />
      <div class="grid gap-2 sm:grid-cols-2 lg:grid-cols-1">
        <USelect
          :model-value="toSelectValue(categoryFilter)"
          :items="categoryItems"
          value-key="value"
          label-key="label"
          aria-label="Kategorie filtern"
          class="w-full"
          @update:model-value="onCategoryChange"
        />
        <USelect
          :model-value="toSelectValue(localeFilter)"
          :items="localeItems"
          value-key="value"
          label-key="label"
          aria-label="Sprache filtern"
          class="w-full"
          @update:model-value="onLocaleChange"
        />
      </div>
      <div class="flex flex-wrap items-center justify-between gap-2">
        <UButton type="submit" color="neutral" variant="outline" size="sm" icon="i-lucide-search">
          Suchen
        </UButton>
        <UButton
          v-if="canPublish"
          type="button"
          color="neutral"
          :variant="includeArchived ? 'soft' : 'ghost'"
          size="sm"
          icon="i-lucide-archive"
          :aria-pressed="includeArchived"
          @click="emit('toggle-archived')"
        >
          {{ includeArchived ? 'Archiv aktiv' : 'Archiv zeigen' }}
        </UButton>
      </div>
    </form>

    <UTabs
      :model-value="statusFilter"
      :items="statusTabs"
      size="xs"
      variant="pill"
      @update:model-value="onStatusTab"
    />

    <AsyncState v-if="!pages.length" state="empty" message="Keine Wikiseiten für diese Auswahl gefunden." />

    <ul v-else class="space-y-2" aria-label="Wikiseiten">
      <li v-for="item in pages" :key="item.id">
        <UButton
          block
          color="neutral"
          :variant="selectedId === item.id ? 'soft' : 'ghost'"
          class="h-auto flex-col items-start gap-1.5 rounded-xl border p-3 text-left transition-colors"
          :class="
            selectedId === item.id
              ? 'border-primary/40 bg-primary/8'
              : 'border-hairline/80 hover:border-hairline hover:bg-surface-muted/50'
          "
          :disabled="busy"
          @click="emit('select', item.id)"
        >
          <div class="flex w-full items-start justify-between gap-2">
            <span class="min-w-0 flex-1 font-medium leading-snug wrap-anywhere">
              {{ item.title }}
            </span>
            <UBadge color="neutral" variant="outline" size="xs" class="shrink-0 uppercase">
              {{ item.locale }}
            </UBadge>
          </div>
          <div class="flex flex-wrap items-center gap-1.5">
            <UBadge
              :color="wikiStatusMeta(item.status).color"
              variant="subtle"
              size="xs"
              :icon="wikiStatusMeta(item.status).icon"
            >
              {{ wikiStatusMeta(item.status).label }}
            </UBadge>
            <UBadge
              v-if="item.has_draft && item.status === 'published'"
              color="warning"
              variant="outline"
              size="xs"
            >
              Entwurf offen
            </UBadge>
            <UBadge color="neutral" variant="soft" size="xs">
              {{ wikiCategoryLabel(item, appLocale) || 'Ohne Kategorie' }}
            </UBadge>
          </div>
          <p class="w-full text-xs text-muted tabular-nums">
            v{{ item.version }} · {{ formatDateTimeDe(item.updated_at) }}
          </p>
        </UButton>
      </li>
    </ul>

    <UButton
      v-if="!pages.length"
      block
      color="primary"
      variant="soft"
      icon="i-lucide-file-plus-2"
      @click="emit('create')"
    >
      Neue Seite erstellen
    </UButton>
  </UCard>
</template>
