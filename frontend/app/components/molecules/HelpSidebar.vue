<script setup lang="ts">
import { ArrowRight, BookOpen } from 'lucide-vue-next'
import SearchField from '~/components/atoms/SearchField.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import { toneAt, toneClass } from '~/lib/tones'
import { cn } from '~/lib/utils'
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
  <nav class="grid min-w-0 gap-3" :aria-label="word('Hilfethemen', 'Help topics')">
    <SearchField
      v-model="query"
      :label="word('Hilfe durchsuchen', 'Search help')"
      :placeholder="word('Kurs, Passwort, Webhook', 'Course, password, webhook')"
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
      <Button v-if="hasActiveFilters" variant="ghost" size="sm" shape="pill" @click="emit('reset-filters')">{{
        word('Filter zurücksetzen', 'Clear filters')
      }}</Button>
    </div>
    <Button variant="tinted" shape="pill" as-child>
      <a
        :href="linkHref({ topic: 'troubleshooting' })"
        @click.prevent="emit('navigate', { topic: 'troubleshooting' })"
        >{{ word('Probleme lösen', 'Troubleshooting') }}</a
      >
    </Button>
    <Button v-if="matchesErrorCode" variant="accent" shape="pill" size="sm" as-child>
      <a
        :href="linkHref({ topic: 'troubleshooting' })"
        @click.prevent="emit('navigate', { topic: 'troubleshooting' })"
        >{{ word('Fehlercodes 401/42501/429/502–504 öffnen', 'Open error codes 401/42501/429/502–504') }}</a
      >
    </Button>
    <ul class="grid max-h-72 gap-2.5 overflow-y-auto pe-1 lg:max-h-[65dvh]">
      <li v-for="({ item }, index) in results" :key="item.id">
        <a
          :href="linkHref({ area: activeArea || undefined, topic: item.id })"
          :aria-label="item.title[lang]"
          :aria-current="normalizedTopic === item.id ? 'page' : undefined"
          :class="
            cn(
              'group flex items-start gap-3 rounded-xl border border-hairline/90 border-t-[3px] border-t-tone bg-card p-3.5 text-sm shadow-2xs transition-all duration-150 hover:-translate-y-0.5 hover:border-tone/50 hover:bg-tone/10 hover:shadow-sm motion-reduce:hover:translate-y-0 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none',
              toneClass[toneAt(index)],
              normalizedTopic === item.id && 'surface-tone ring-1 ring-tone/45',
            )
          "
          @click.prevent="emit('navigate', { area: activeArea || undefined, topic: item.id })"
        >
          <span class="grid size-8 shrink-0 place-items-center rounded-lg bg-tone/15 text-tone">
            <BookOpen class="size-4" aria-hidden="true" />
          </span>
          <span class="grid min-w-0 flex-1 gap-0.5">
            <strong class="font-display font-semibold text-foreground wrap-anywhere">{{
              item.title[lang]
            }}</strong>
            <span class="line-clamp-2 text-xs text-muted-foreground">{{ item.summary[lang] }}</span>
          </span>
          <ArrowRight
            aria-hidden="true"
            class="mt-1 size-4 shrink-0 text-tone transition-transform duration-150 group-hover:translate-x-0.5"
          />
        </a>
      </li>
    </ul>
    <p v-if="!results.length" class="text-sm text-muted-foreground">
      {{ word('Keine passenden Themen.', 'No matching topics.') }}
    </p>
  </nav>
</template>
