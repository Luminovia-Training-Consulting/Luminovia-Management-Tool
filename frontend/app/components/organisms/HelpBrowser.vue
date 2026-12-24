<script setup lang="ts">
import { computed, nextTick, ref, useId, watch } from 'vue'
import HelpArticleCard from '~/components/molecules/HelpArticleCard.vue'
import HelpSidebar from '~/components/molecules/HelpSidebar.vue'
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
    brandLogo: '/brand/luminovia-logo-mark-160.webp',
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
const articleId = useId()
const articleCard = ref<InstanceType<typeof HelpArticleCard>>()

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
  if (props.area) emit('navigate', { area: undefined, topic: props.topic })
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
  articleCard.value?.focusHeading()
})
</script>

<template>
  <component
    :is="embedded ? 'div' : 'main'"
    :class="embedded ? 'grid gap-5' : 'min-h-dvh bg-background p-4 text-foreground sm:p-8'"
  >
    <a
      :href="'#' + articleId"
      class="sr-only focus:not-sr-only focus:fixed focus:top-3 focus:left-3 focus:z-50 focus:rounded-full focus:bg-background focus:px-4 focus:py-2 focus:text-sm focus:font-medium focus:text-foreground focus:shadow-md focus:ring-2 focus:ring-ring focus:outline-none"
    >
      {{ word('Direkt zum Artikel springen', 'Skip to article') }}
    </a>
    <div :class="embedded ? 'grid min-w-0 gap-5' : 'mx-auto grid max-w-6xl gap-5'">
      <header
        v-if="!embedded"
        class="flex flex-wrap items-center justify-between gap-3 rounded-3xl border surface-hero tone-mint p-5 shadow-xs sm:p-6"
      >
        <h1
          class="flex min-w-0 items-center gap-3 font-display text-2xl font-semibold tracking-tight wrap-anywhere"
        >
          <img :src="brandLogo" class="size-10 object-contain" alt="" />{{ brandName }} ·
          {{ word('Hilfe', 'Help') }}
        </h1>
        <div class="flex flex-wrap gap-2">
          <UButton color="neutral" variant="outline" class="rounded-full" @click="emit('toggle-lang')">{{
            word('English', 'Deutsch')
          }}</UButton>
          <template v-if="authenticated && isInternal">
            <div
              v-if="$slots['support-link']"
              class="[&>a]:inline-flex [&>a]:min-h-11 [&>a]:shrink-0 [&>a]:items-center [&>a]:justify-center [&>a]:gap-2 [&>a]:rounded-full [&>a]:bg-primary/15 [&>a]:px-4 [&>a]:py-2 [&>a]:text-sm [&>a]:font-semibold [&>a]:text-primary [&>a]:ring-1 [&>a]:ring-inset [&>a]:ring-primary/25 [&>a]:transition-all [&>a]:duration-150 hover:[&>a]:bg-primary/25 focus-visible:[&>a]:outline-2 focus-visible:[&>a]:outline-offset-2 focus-visible:[&>a]:outline-ring"
            >
              <slot name="support-link" />
            </div>
            <UButton
              v-else
              href="/support?new=1"
              color="primary"
              variant="soft"
              class="rounded-full ring-1 ring-inset ring-primary/25"
            >
              {{ word('Support kontaktieren', 'Contact support') }}
            </UButton>
          </template>
          <slot name="header-actions" />
        </div>
      </header>
      <div v-else class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="font-display text-xl font-semibold tracking-tight">
          {{ word('Hilfe & FAQ', 'Help & FAQ') }}
        </h2>
        <UButton
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
          @click="emit('toggle-lang')"
          >{{ word('English', 'Deutsch') }}</UButton
        >
      </div>
      <div class="grid min-w-0 items-start gap-5 lg:grid-cols-[20rem_1fr]">
        <HelpSidebar
          v-model:query="query"
          :lang="lang"
          :areas="areas"
          :available-areas="availableAreas"
          :active-area="activeArea"
          :results="results"
          :normalized-topic="normalizedTopic"
          :has-active-filters="hasActiveFilters"
          :matches-error-code="matchesErrorCode"
          :link-href="linkHref"
          @change-area="changeArea"
          @reset-filters="resetFilters"
          @navigate="emit('navigate', $event)"
        />
        <div :id="articleId" tabindex="-1" class="min-w-0 scroll-mt-6 focus:outline-none">
          <HelpArticleCard
            ref="articleCard"
            :lang="lang"
            :unknown-topic="unknownTopic"
            :selected="selected"
            :authenticated="authenticated"
            :target="target"
            :visible-modules="visibleModules"
            :visible-recovery="visibleRecovery"
            :error-code-guides="errorCodeGuides"
            :link-href="linkHref"
            @navigate="emit('navigate', $event)"
          >
            <template #open-target="{ target: sectionTarget }">
              <slot name="open-target" :target="sectionTarget">
                <a :href="sectionTarget">{{ word('Bereich öffnen', 'Open section') }}</a>
              </slot>
            </template>
          </HelpArticleCard>
        </div>
      </div>
      <slot name="footer" />
    </div>
  </component>
</template>
