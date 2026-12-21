<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Select from '~/components/ui/Select.vue'
import SearchField from '~/components/atoms/SearchField.vue'
import type { GuideArea, GuideModule, HelpCatalogue } from '../../../shared/help/guide'

const props = withDefaults(
  defineProps<{
    catalog: HelpCatalogue
    lmsTopicIds: ReadonlySet<string>
    staffTopicIds: ReadonlySet<string>
    lmsAvailable: boolean
    authenticated: boolean
    isStaff: boolean
    lang: 'de' | 'en'
    topic?: string
    area?: string
    basePath?: string
    embedded?: boolean
    brandName?: string
    brandLogo?: string
    isInternal?: boolean
    resolveTarget?: (path: string) => string | undefined
  }>(),
  {
    topic: undefined,
    area: '',
    basePath: '/help',
    embedded: false,
    brandName: '',
    brandLogo: '',
    isInternal: true,
    resolveTarget: undefined,
  },
)

const emit = defineEmits<{
  'toggle-lang': []
  'update:area': [value: string]
  navigate: [query: { area?: string; topic?: string }]
}>()

const areas: Record<GuideArea, [string, string]> = {
  access: ['Zugang', 'Access'],
  courses: ['Kurse', 'Courses'],
  communication: ['Kommunikation', 'Communication'],
  finance: ['Finanzen', 'Finance'],
  administration: ['Verwaltung', 'Administration'],
  integrations: ['Schnittstellen', 'Integrations'],
  portal: ['Portal', 'Portal'],
}

const errorCodeGuides = [
  {
    code: '401 / PGRST301',
    title: ['Sitzung abgelaufen', 'Session expired'],
    body: [
      'Lade die Seite neu und melde dich erneut an. Prüfe vor dem erneuten Absenden von Formularen, ob eine Änderung bereits gespeichert wurde.',
      'Reload the page and sign in again. Check whether a change was already saved before submitting a form again.',
    ],
  },
  {
    code: '42501 / 403',
    title: ['Zugriff verweigert', 'Permission denied'],
    body: [
      'Prüfe das angemeldete Konto und deine Rolle. Wenn du Zugriff benötigst, wende dich mit Zeitpunkt und Bereich an die Verwaltung oder den Support – teile keine Passwörter oder Tokens.',
      'Check the signed-in account and your role. If you need access, contact administration or support with the time and section—never share passwords or tokens.',
    ],
  },
  {
    code: '429',
    title: ['Zu viele Anfragen', 'Too many requests'],
    body: [
      'Warte kurz (30–60 Sekunden), vermeide Mehrfachklicks oder parallele Neuladevorgänge und wiederhole den Aufruf danach einmal.',
      'Wait briefly (30–60 seconds), avoid repeated clicks or parallel reloads, then retry the action once.',
    ],
  },
  {
    code: '502 / 503 / 504',
    title: ['Dienst vorübergehend nicht erreichbar', 'Service temporarily unavailable'],
    body: [
      'Prüfe deine Verbindung, warte 1–2 Minuten und aktualisiere den Bereich. Bei unklarem Speicherstand kontrolliere zuerst den aktuellen Datensatz, um doppelte Einträge zu vermeiden.',
      'Check your connection, wait 1–2 minutes and refresh the section. If a save result is unclear, inspect the current record first to avoid duplicates.',
    ],
  },
] as const

const word = (de: string, en: string) => (props.lang === 'de' ? de : en)
const query = ref('')
const heading = ref<HTMLElement>()

const visibleModules = computed<GuideModule[]>(() =>
  props.catalog.modules.filter((item) => {
    if (!props.lmsAvailable && props.lmsTopicIds.has(item.id)) return false
    if (props.authenticated && !props.isStaff && props.staffTopicIds.has(item.id)) return false
    return true
  }),
)

const availableAreas = computed<GuideArea[]>(() => [
  ...new Set(visibleModules.value.map((item) => item.area ?? 'portal')),
])

const normalizedTopic = computed(() => (props.topic === 'wiki' ? 'forum' : props.topic))
const troubleshooting = computed(() => normalizedTopic.value === 'troubleshooting')
const selected = computed(() => visibleModules.value.find((item) => item.id === normalizedTopic.value))
const unknownTopic = computed(() => !!normalizedTopic.value && !troubleshooting.value && !selected.value)
const activeArea = computed(() => availableAreas.value.find((id) => id === props.area) ?? '')

function changeArea(value?: string) {
  const nextArea = value ?? ''
  const keepTopic =
    !nextArea ||
    troubleshooting.value ||
    (selected.value !== undefined && (selected.value.area ?? 'portal') === nextArea)
  emit('navigate', {
    area: nextArea || undefined,
    topic: keepTopic ? props.topic : undefined,
  })
}

function resetFilters() {
  query.value = ''
  if (props.area) {
    emit('navigate', { area: undefined, topic: props.topic })
  }
}

const fold = (value: string) =>
  value.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').replaceAll('ß', 'ss')

const indexedModules = computed(() =>
  visibleModules.value.map((item) => ({
    item,
    title: fold(item.title.de + ' ' + item.title.en),
    body: fold(JSON.stringify([item.keywords, item.summary, item.steps, item.problem, item.resolution])),
  })),
)

const results = computed(() => {
  const words = fold(query.value).match(/[\p{L}\p{N}]+/gu) ?? []
  const matches = indexedModules.value.filter(
    ({ item, title, body }) =>
      (!activeArea.value || activeArea.value === (item.area ?? 'portal')) &&
      words.every((token) => title.includes(token) || body.includes(token)),
  )
  if (!words.length) return matches
  const foldedQuery = fold(query.value.trim())
  const score = (entry: (typeof matches)[number]) =>
    words.filter((token) => entry.title.includes(token)).length * 2 +
    (foldedQuery && entry.title.includes(foldedQuery) ? 1 : 0)
  return [...matches].sort((a, b) => score(b) - score(a))
})

const matchesErrorCode = computed(() => /\b(?:401|403|42501|429|502|503|504|pgrst301)\b/i.test(query.value))
const hasActiveFilters = computed(() => query.value.trim().length > 0 || !!activeArea.value)
const visibleRecovery = computed(() => {
  const visibleIds = new Set(visibleModules.value.map((item) => item.id))
  return props.catalog.recovery.filter(
    (item) => visibleIds.has(item.topic) || !props.catalog.modules.some((row) => row.id === item.topic),
  )
})

const target = computed(() => {
  const path = selected.value?.path
  if (!path || !path.startsWith('/') || path.startsWith('//')) return undefined
  return props.resolveTarget ? props.resolveTarget(path) : path
})

function linkHref(targetQuery: { area?: string; topic?: string }) {
  const params = new URLSearchParams()
  if (targetQuery.area) params.set('area', targetQuery.area)
  if (targetQuery.topic) params.set('topic', targetQuery.topic)
  const search = params.toString()
  return search ? props.basePath + '?' + search : props.basePath
}

watch(normalizedTopic, async () => {
  await nextTick()
  heading.value?.focus()
})
</script>
<template>
  <component
    :is="embedded ? 'div' : 'main'"
    :class="embedded ? 'grid gap-5' : 'min-h-dvh bg-background p-4 text-foreground sm:p-8'"
  >
    <div :class="embedded ? 'grid min-w-0 gap-5' : 'mx-auto grid max-w-6xl gap-5'">
      <header v-if="!embedded" class="flex flex-wrap items-center justify-between gap-3">
        <h1 class="flex min-w-0 items-center gap-2 text-xl font-semibold wrap-anywhere">
          <img v-if="brandLogo" :src="brandLogo" class="size-10 object-contain" alt="" />{{ brandName }} ·
          {{ word('Hilfe', 'Help') }}
        </h1>
        <div class="flex flex-wrap gap-2">
          <Button variant="outline" @click="emit('toggle-lang')">{{ word('English', 'Deutsch') }}</Button>
          <Button v-if="authenticated && isInternal" variant="outline" as-child>
            <slot name="support-link">
              <a href="/support?new=1">{{ word('Support kontaktieren', 'Contact support') }}</a>
            </slot>
          </Button>
          <slot name="header-actions" />
        </div>
      </header>
      <div v-else class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="text-lg font-semibold">{{ word('Hilfe & FAQ', 'Help & FAQ') }}</h2>
        <Button variant="outline" size="sm" @click="emit('toggle-lang')">{{
          word('English', 'Deutsch')
        }}</Button>
      </div>
      <div class="grid min-w-0 items-start gap-5 lg:grid-cols-[20rem_1fr]">
        <nav class="grid min-w-0 gap-2" :aria-label="word('Hilfethemen', 'Help topics')">
          <SearchField
            v-model="query"
            :label="word('Hilfe durchsuchen', 'Search help')"
            :placeholder="word('Hilfe durchsuchen', 'Search help')"
            maxlength="160"
          />
          <Select :model-value="activeArea" :aria-label="word('Bereich', 'Area')" @update:model-value="changeArea">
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
            <Button v-if="hasActiveFilters" variant="ghost" size="sm" @click="resetFilters">{{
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
              >{{
                word('Fehlercodes 401/42501/429/502–504 öffnen', 'Open error codes 401/42501/429/502–504')
              }}</a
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
        <Card class="grid min-w-0 gap-4 p-5 wrap-anywhere">
          <p v-if="unknownTopic" role="status" class="rounded-md border bg-muted p-3 text-sm">
            {{
              word(
                'Diese Anleitung gibt es nicht oder sie ist für dein Konto nicht verfügbar. Wähle unten einen Bereich oder die Problemlösung.',
                'This guide does not exist or is not available for your account. Choose a section below or open troubleshooting.',
              )
            }}
          </p>
          <h2 ref="heading" tabindex="-1" class="text-xl font-semibold focus:outline-none">
            {{ selected?.title[lang] ?? word('Probleme lösen', 'Troubleshooting') }}
          </h2>
          <template v-if="selected">
            <p>{{ selected.summary[lang] }}</p>
            <ol class="list-decimal space-y-2 ps-5">
              <li v-for="step in selected.steps[lang]" :key="step">{{ step }}</li>
            </ol>
            <h3 class="font-semibold">{{ selected.problem[lang] }}</h3>
            <ul class="list-disc space-y-2 ps-5">
              <li v-for="step in selected.resolution[lang]" :key="step">{{ step }}</li>
            </ul>
            <Button v-if="authenticated && target" as-child class="justify-self-start">
              <slot name="open-target" :target="target">
                <a :href="target">{{ word('Bereich öffnen', 'Open section') }}</a>
              </slot>
            </Button>
          </template>
          <template v-else>
            <article v-for="item in visibleRecovery" :key="item.topic" class="grid gap-1">
              <h3 class="font-semibold">{{ item.title[lang] }}</h3>
              <p>{{ item.body[lang] }}</p>
              <a
                v-if="visibleModules.some((row) => row.id === item.topic)"
                class="underline underline-offset-4"
                :href="linkHref({ topic: item.topic })"
                @click.prevent="emit('navigate', { topic: item.topic })"
                >{{ word('Anleitung öffnen', 'View instructions') }}</a
              >
            </article>
            <section class="grid gap-3 border-t pt-4">
              <h3 class="text-base font-semibold">
                {{ word('Häufige Fehlercodes & Lösungen', 'Common error codes & troubleshooting') }}
              </h3>
              <article v-for="entry in errorCodeGuides" :key="entry.code" class="grid gap-1">
                <h4 class="font-medium">{{ entry.code }} · {{ word(entry.title[0], entry.title[1]) }}</h4>
                <p class="text-sm text-muted-foreground">{{ word(entry.body[0], entry.body[1]) }}</p>
              </article>
            </section>
          </template>
        </Card>
      </div>
      <slot name="footer" />
    </div>
  </component>
</template>
