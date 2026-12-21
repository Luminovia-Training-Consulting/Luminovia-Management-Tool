<script setup lang="ts">
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import type { GuideArea, GuideModule } from '../../../shared/help/guide'

const props = defineProps<{
  lang: 'de' | 'en'
  areas: Record<GuideArea, [string, string]>
  availableAreas: GuideArea[]
  activeArea: string
  results: { item: GuideModule }[]
  normalizedTopic?: string
  hasActiveFilters: boolean
  matchesErrorCode: boolean
  linkHref: (query: { area?: string; topic?: string }) => string
}>()

const query = defineModel<string>('query', { required: true })

const emit = defineEmits<{
  'change-area': [value: string | undefined]
  'reset-filters': []
  navigate: [query: { area?: string; topic?: string }]
}>()

const word = (de: string, en: string) => (props.lang === 'de' ? de : en)
</script>

<template>
  <nav class="grid min-w-0 gap-2" :aria-label="word('Hilfethemen', 'Help topics')">
    <SearchField
      v-model="query"
      :label="word('Hilfe durchsuchen', 'Search help')"
      :placeholder="word('Hilfe durchsuchen', 'Search help')"
      maxlength="160"
    />
    <Select
      :model-value="activeArea"
      :aria-label="word('Bereich', 'Area')"
      @update:model-value="emit('change-area', $event)"
    >
      <option value="">{{ word('Alle Bereiche', 'All areas') }}</option>
      <option v-for="id in availableAreas" :key="id" :value="id">
        {{ word(...areas[id]) }}
      </option>
    </Select>
    <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
      <p role="status" aria-live="polite">
        {{ results.length }}
        {{
          word(
            results.length === 1 ? 'Anleitung gefunden' : 'Anleitungen gefunden',
            results.length === 1 ? 'guide found' : 'guides found',
          )
        }}
      </p>
      <Button v-if="hasActiveFilters" variant="ghost" size="sm" @click="emit('reset-filters')">{{
        word('Filter zurücksetzen', 'Clear filters')
      }}</Button>
    </div>
    <Button variant="secondary" as-child>
      <a
        :href="linkHref({ topic: 'troubleshooting' })"
        @click.prevent="emit('navigate', { topic: 'troubleshooting' })"
        >{{ word('Probleme lösen', 'Troubleshooting') }}</a
      >
    </Button>
    <Button v-if="matchesErrorCode" variant="outline" size="sm" as-child>
      <a
        :href="linkHref({ topic: 'troubleshooting' })"
        @click.prevent="emit('navigate', { topic: 'troubleshooting' })"
        >{{ word('Fehlercodes 401/42501/429/502–504 öffnen', 'Open error codes 401/42501/429/502–504') }}</a
      >
    </Button>
    <ul class="max-h-56 divide-y overflow-y-auto lg:max-h-[65dvh]">
      <li v-for="{ item } in results" :key="item.id">
        <Button
          :variant="normalizedTopic === item.id ? 'secondary' : 'ghost'"
          class="h-auto w-full justify-start py-3 text-left whitespace-normal"
          as-child
        >
          <a
            :href="linkHref({ area: activeArea || undefined, topic: item.id })"
            @click.prevent="emit('navigate', { area: activeArea || undefined, topic: item.id })"
            >{{ item.title[lang] }}</a
          >
        </Button>
      </li>
    </ul>
    <p v-if="!results.length" class="text-sm text-muted-foreground">
      {{ word('Keine passenden Themen.', 'No matching topics.') }}
    </p>
  </nav>
</template>
