<script setup lang="ts">
import type { CommandPaletteGroup, CommandPaletteItem } from '@nuxt/ui'
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import type { NavigationGroupData } from '~/components/molecules/NavigationGroup.vue'
import { pickText, type AppLocale } from '~/lib/i18n'
import type { HubRouteEntry } from '~/lib/navigation'
import { categories, type SearchItem } from '~/lib/portal-search'

type Theme = 'light' | 'dark' | 'system'

interface PaletteCommandItem extends CommandPaletteItem {
  id: string
  label: string
  group: string
  icon: string
  badge?: string
  badgeActive?: boolean
  badgeTone?: boolean
  showArrow?: boolean
  searchPath?: string
}

const props = withDefaults(
  defineProps<{
    open: boolean
    groups: readonly NavigationGroupData[]
    hubRoutes?: readonly HubRouteEntry[]
    recentRoutes?: readonly string[]
    homeTo?: string
    searchEnabled?: boolean
    theme?: Theme
    locale?: AppLocale
    collapsed?: boolean
    searchLive?: (term: string, signal: AbortSignal) => Promise<readonly SearchItem[]>
  }>(),
  {
    hubRoutes: () => [],
    recentRoutes: () => [],
    homeTo: '/',
    searchEnabled: false,
    theme: 'system',
    locale: 'de',
    collapsed: false,
  },
)

const emit = defineEmits<{
  'update:open': [value: boolean]
  'update:theme': [value: Theme]
  'update:locale': [value: AppLocale]
  follow: [to: string]
  search: [term: string]
  toggleSidebar: []
  showShortcuts: []
}>()

const query = ref('')
const liveResults = shallowRef<readonly SearchItem[]>([])
const liveLoading = ref(false)
let debounceTimer: ReturnType<typeof setTimeout> | undefined
let liveController: AbortController | undefined

const modalOpen = computed({
  get: () => props.open,
  set: (value: boolean) => emit('update:open', value),
})

const trimmedQuery = computed(() => query.value.trim())
const normalizedQuery = computed(() => trimmedQuery.value.toLocaleLowerCase(props.locale))

const textRecent = computed(() => pickText(props.locale, 'Zuletzt besucht', 'Recently visited'))
const textQuick = computed(() => pickText(props.locale, 'Schnellzugriffe', 'Quick access'))
const textActions = computed(() => pickText(props.locale, 'Aktionen', 'Actions'))
const textResults = computed(() => pickText(props.locale, 'Suchergebnisse', 'Search results'))
const textActiveBadge = computed(() => pickText(props.locale, 'Aktiv', 'Active'))
const textRecentBadge = computed(() => pickText(props.locale, 'Zuletzt', 'Recent'))

const inputProps = computed(() => ({
  type: 'search' as const,
  maxlength: 100,
  autocomplete: 'off' as const,
  'aria-label': pickText(props.locale, 'Befehle und Bereiche filtern', 'Filter commands and sections'),
}))

function handleRouteSelect(event: Event, to: string) {
  const original = (event as CustomEvent<{ originalEvent?: Event }>).detail?.originalEvent
  if (
    original instanceof MouseEvent &&
    (original.metaKey || original.ctrlKey || original.shiftKey || original.altKey || original.button !== 0)
  ) {
    return
  }
  emit('update:open', false)
  emit('follow', to)
}

function runCommand(callback: () => void) {
  emit('update:open', false)
  callback()
}

function executeSearch() {
  emit('update:open', false)
  emit('search', trimmedQuery.value)
}

const permittedPaths = computed(() => {
  const allowed = new Set(props.groups.flatMap((group) => group.items.map((i) => i.to)))
  for (const hub of props.hubRoutes) allowed.add(hub.to)
  return allowed
})

const labelByPath = computed(() => {
  const map = new Map<string, { label: string; icon: string }>()
  map.set(props.homeTo || '/', {
    label: pickText(props.locale, 'Startseite', 'Home'),
    icon: 'i-lucide-house',
  })
  map.set('/notifications', {
    label: pickText(props.locale, 'Benachrichtigungen', 'Notifications'),
    icon: 'i-lucide-bell',
  })
  if (props.searchEnabled)
    map.set('/search', { label: pickText(props.locale, 'Suche', 'Search'), icon: 'i-lucide-search' })
  for (const group of props.groups) {
    for (const item of group.items)
      map.set(item.to, { label: item.label, icon: item.icon ?? 'i-lucide-circle' })
  }
  for (const hub of props.hubRoutes) {
    if (!map.has(hub.to)) map.set(hub.to, { label: hub.label, icon: hub.icon ?? 'i-lucide-compass' })
  }
  return map
})

const recentItems = computed<PaletteCommandItem[]>(() => {
  if (normalizedQuery.value) return []
  const allowed = permittedPaths.value
  const list: PaletteCommandItem[] = []
  for (const path of props.recentRoutes) {
    if (path !== props.homeTo && path !== '/notifications' && path !== '/search' && !allowed.has(path)) {
      continue
    }
    const meta = labelByPath.value.get(path)
    if (!meta) continue
    list.push({
      id: `recent:${path}`,
      label: meta.label,
      group: textRecent.value,
      to: path,
      searchPath: path,
      icon: 'i-lucide-clock',
      badge: textRecentBadge.value,
      showArrow: true,
      onSelect: (e) => handleRouteSelect(e, path),
    })
    if (list.length >= 4) break
  }
  return list
})

const quickLinks = computed<PaletteCommandItem[]>(() => {
  const allowed = permittedPaths.value
  const homePath = props.homeTo || '/'
  const items: PaletteCommandItem[] = []
  const pushRoute = (id: string, label: string, to: string, icon: string) => {
    items.push({
      id,
      label,
      group: textQuick.value,
      to,
      searchPath: to,
      icon,
      onSelect: (e) => handleRouteSelect(e, to),
    })
  }
  if (allowed.has(homePath) || props.groups.length > 0) {
    pushRoute('quick:/', pickText(props.locale, 'Startseite', 'Home'), homePath, 'i-lucide-house')
  }
  if (props.searchEnabled) {
    pushRoute('quick:/search', pickText(props.locale, 'Suche', 'Search'), '/search', 'i-lucide-search')
  }
  if (allowed.has('/calendar')) {
    pushRoute(
      'quick:/calendar',
      pickText(props.locale, 'Kalender', 'Calendar'),
      '/calendar',
      'i-lucide-calendar-days',
    )
  }
  if (allowed.has('/courses')) {
    pushRoute('quick:/courses', pickText(props.locale, 'Kurse', 'Courses'), '/courses', 'i-lucide-book-open')
  }
  if (props.searchEnabled && allowed.has('/communication')) {
    pushRoute('quick:/chat', 'Chats', '/chat', 'i-lucide-message-square')
  }
  pushRoute(
    'quick:/notifications',
    pickText(props.locale, 'Benachrichtigungen', 'Notifications'),
    '/notifications',
    'i-lucide-bell',
  )
  if (allowed.has('/profile')) {
    pushRoute(
      'quick:/profile',
      pickText(props.locale, 'Profil', 'Profile'),
      '/profile',
      'i-lucide-user-round',
    )
  }
  if (allowed.has('/settings')) {
    pushRoute(
      'quick:/settings',
      pickText(props.locale, 'Einstellungen', 'Settings'),
      '/settings',
      'i-lucide-settings-2',
    )
  }
  return items
})

const quickCommands = computed<PaletteCommandItem[]>(() => [
  {
    id: 'cmd:theme:light',
    label: pickText(props.locale, 'Farbschema: Hell', 'Colour scheme: Light'),
    group: textActions.value,
    icon: 'i-lucide-sun',
    badge: props.theme === 'light' ? textActiveBadge.value : undefined,
    badgeActive: props.theme === 'light',
    onSelect: () => runCommand(() => emit('update:theme', 'light')),
  },
  {
    id: 'cmd:theme:dark',
    label: pickText(props.locale, 'Farbschema: Dunkel', 'Colour scheme: Dark'),
    group: textActions.value,
    icon: 'i-lucide-moon',
    badge: props.theme === 'dark' ? textActiveBadge.value : undefined,
    badgeActive: props.theme === 'dark',
    onSelect: () => runCommand(() => emit('update:theme', 'dark')),
  },
  {
    id: 'cmd:theme:system',
    label: pickText(props.locale, 'Farbschema: System', 'Colour scheme: System'),
    group: textActions.value,
    icon: 'i-lucide-monitor',
    badge: props.theme === 'system' ? textActiveBadge.value : undefined,
    badgeActive: props.theme === 'system',
    onSelect: () => runCommand(() => emit('update:theme', 'system')),
  },
  {
    id: 'cmd:locale:de',
    label: pickText(props.locale, 'Sprache: Deutsch (DE)', 'Language: German (DE)'),
    group: textActions.value,
    icon: 'i-lucide-languages',
    badge: props.locale === 'de' ? textActiveBadge.value : undefined,
    badgeActive: props.locale === 'de',
    onSelect: () => runCommand(() => emit('update:locale', 'de')),
  },
  {
    id: 'cmd:locale:en',
    label: pickText(props.locale, 'Sprache: English (EN)', 'Language: English (EN)'),
    group: textActions.value,
    icon: 'i-lucide-languages',
    badge: props.locale === 'en' ? textActiveBadge.value : undefined,
    badgeActive: props.locale === 'en',
    onSelect: () => runCommand(() => emit('update:locale', 'en')),
  },
  {
    id: 'cmd:sidebar',
    label: props.collapsed
      ? pickText(props.locale, 'Seitenleiste ausklappen', 'Expand sidebar')
      : pickText(props.locale, 'Seitenleiste einklappen', 'Collapse sidebar'),
    group: textActions.value,
    icon: props.collapsed ? 'i-lucide-panel-left-open' : 'i-lucide-panel-left-close',
    onSelect: () => runCommand(() => emit('toggleSidebar')),
  },
  {
    id: 'cmd:shortcuts',
    label: pickText(props.locale, 'Tastaturkürzel anzeigen', 'Show keyboard shortcuts'),
    group: textActions.value,
    icon: 'i-lucide-keyboard',
    onSelect: () => runCommand(() => emit('showShortcuts')),
  },
])

const routeEntries = computed<PaletteCommandItem[]>(() => {
  const recentSet = new Set(props.recentRoutes)
  const seen = new Set<string>()
  const entries: PaletteCommandItem[] = []
  for (const group of props.groups) {
    for (const item of group.items) {
      seen.add(item.to)
      entries.push({
        id: `route:${item.to}`,
        label: item.label,
        group: group.label,
        to: item.to,
        searchPath: item.to,
        icon: item.icon ?? 'i-lucide-circle',
        badge: item.active
          ? textActiveBadge.value
          : recentSet.has(item.to)
            ? textRecentBadge.value
            : undefined,
        badgeActive: Boolean(item.active),
        showArrow: true,
        onSelect: (e) => handleRouteSelect(e, item.to),
      })
    }
  }
  for (const hub of props.hubRoutes) {
    if (seen.has(hub.to)) continue
    seen.add(hub.to)
    entries.push({
      id: `hub:${hub.to}`,
      label: hub.label,
      group: hub.group,
      to: hub.to,
      searchPath: hub.to,
      icon: hub.icon ?? 'i-lucide-compass',
      badge: recentSet.has(hub.to) ? textRecentBadge.value : undefined,
      showArrow: true,
      onSelect: (e) => handleRouteSelect(e, hub.to),
    })
  }
  return entries
})

const liveEntries = computed<PaletteCommandItem[]>(() =>
  liveResults.value.slice(0, 6).map((item) => ({
    id: `live:${item.kind}:${item.id}`,
    label: item.title,
    description: item.detail || undefined,
    group: textResults.value,
    to: item.url,
    searchPath: item.url,
    icon: 'i-lucide-search',
    badge: categories[item.kind],
    showArrow: true,
    onSelect: (e) => handleRouteSelect(e, item.url),
  })),
)

const matchesQuery = (item: PaletteCommandItem) => {
  const needle = normalizedQuery.value
  if (!needle) return true
  return (
    item.label.toLocaleLowerCase(props.locale).includes(needle) ||
    item.group.toLocaleLowerCase(props.locale).includes(needle) ||
    (item.searchPath?.toLocaleLowerCase(props.locale).includes(needle) ?? false)
  )
}

const filteredQuick = computed(() => quickLinks.value.filter(matchesQuery))
const filteredCommands = computed(() => quickCommands.value.filter(matchesQuery))
const filteredRoutes = computed(() => {
  const excluded = new Set<string>()
  for (const item of filteredQuick.value) {
    if (item.searchPath) excluded.add(item.searchPath)
  }
  if (!normalizedQuery.value) {
    for (const item of recentItems.value) {
      if (item.searchPath) excluded.add(item.searchPath)
    }
  }
  return routeEntries.value.filter((item) => {
    if (!matchesQuery(item)) return false
    return !item.searchPath || !excluded.has(item.searchPath)
  })
})

const groupedRoutes = computed(() => {
  const buckets = new Map<string, PaletteCommandItem[]>()
  for (const item of filteredRoutes.value) {
    const existing = buckets.get(item.group)
    if (existing) existing.push(item)
    else buckets.set(item.group, [item])
  }
  return Array.from(buckets.entries()).map(([label, items], index) => ({
    id: `routes:${index}:${label}`,
    label,
    items,
  }))
})

const searchEntry = computed<PaletteCommandItem | undefined>(() => {
  if (!props.searchEnabled) return undefined
  return {
    id: 'action:search',
    label: pickText(props.locale, 'Im gesamten Portal suchen', 'Search the entire portal'),
    group: pickText(props.locale, 'Volltextsuche', 'Full-text search'),
    icon: 'i-lucide-search',
    badge: trimmedQuery.value ? trimmedQuery.value : undefined,
    badgeTone: true,
    showArrow: true,
    onSelect: () => executeSearch(),
  }
})

const commandGroups = computed<CommandPaletteGroup<CommandPaletteItem>[]>(() => {
  const groups: CommandPaletteGroup<CommandPaletteItem>[] = []
  if (recentItems.value.length) {
    groups.push({ id: 'recent', label: textRecent.value, items: recentItems.value, ignoreFilter: true })
  }
  if (filteredQuick.value.length) {
    groups.push({ id: 'quick', label: textQuick.value, items: filteredQuick.value, ignoreFilter: true })
  }
  if (liveEntries.value.length) {
    groups.push({ id: 'live', label: textResults.value, items: liveEntries.value, ignoreFilter: true })
  }
  for (const routeGroup of groupedRoutes.value) {
    groups.push({ ...routeGroup, ignoreFilter: true })
  }
  if (filteredCommands.value.length) {
    groups.push({
      id: 'commands',
      label: textActions.value,
      items: filteredCommands.value,
      ignoreFilter: true,
    })
  }
  if (searchEntry.value) {
    groups.push({
      id: 'search',
      label: pickText(props.locale, 'Volltextsuche', 'Full-text search'),
      items: [searchEntry.value],
      ignoreFilter: true,
    })
  }
  return groups
})

function cancelLiveSearch() {
  if (debounceTimer !== undefined) {
    clearTimeout(debounceTimer)
    debounceTimer = undefined
  }
  liveController?.abort()
  liveController = undefined
  liveLoading.value = false
}

watch([trimmedQuery, () => props.open], ([term, open]) => {
  cancelLiveSearch()
  if (!open || !props.searchEnabled || !props.searchLive || Array.from(term).length < 2) {
    liveResults.value = []
    return
  }
  debounceTimer = setTimeout(() => {
    const controller = new AbortController()
    liveController = controller
    liveLoading.value = true
    void props
      .searchLive?.(term, controller.signal)
      .then((rows) => {
        if (controller.signal.aborted) return
        liveResults.value = rows
      })
      .catch(() => {
        if (controller.signal.aborted) return
        liveResults.value = []
      })
      .finally(() => {
        if (liveController === controller) {
          liveController = undefined
          liveLoading.value = false
        }
      })
  }, 220)
})

watch(
  () => props.open,
  (open) => {
    if (open) {
      query.value = ''
      liveResults.value = []
    }
    cancelLiveSearch()
  },
)

onBeforeUnmount(() => {
  cancelLiveSearch()
})
</script>

<template>
  <UModal
    v-model:open="modalOpen"
    :title="pickText(locale, 'Schnellsuche', 'Quick search')"
    :description="
      pickText(
        locale,
        'Zu Bereichen springen, Aktionen ausführen oder das Portal durchsuchen.',
        'Jump to sections, run actions or search the portal.',
      )
    "
    :ui="{
      content: 'sm:max-w-[38rem] overflow-hidden',
      body: 'p-0 sm:p-0 overflow-hidden',
      footer: 'bg-surface-muted/35',
    }"
  >
    <template #body>
      <UCommandPalette
        v-model:search-term="query"
        :groups="commandGroups"
        :loading="liveLoading"
        ignore-filter
        preserve-group-order
        autofocus
        :back="false"
        :fuse="{ resultLimit: 50 }"
        :placeholder="
          pickText(locale, 'Bereich, Aktion oder Inhalt suchen …', 'Search section, action or content …')
        "
        :input="inputProps"
        class="max-h-[min(65dvh,32rem)]"
      >
        <template #item-trailing="{ item }">
          <UBadge
            v-if="item.badge"
            :color="item.badgeActive || item.badgeTone ? 'primary' : 'neutral'"
            variant="soft"
            :class="item.badgeTone ? 'max-w-40 truncate' : undefined"
          >
            {{ item.badge }}
          </UBadge>
          <UIcon
            v-if="item.showArrow"
            name="i-lucide-arrow-right"
            class="size-4 shrink-0 text-muted-foreground"
            aria-hidden="true"
          />
        </template>
        <template #empty>
          <p v-if="liveLoading" role="status" class="text-sm text-muted-foreground">
            {{ pickText(locale, 'Suche läuft …', 'Searching …') }}
          </p>
          <p v-else class="text-sm text-muted-foreground">
            {{ pickText(locale, 'Kein passender Bereich gefunden.', 'No matching section found.') }}
          </p>
        </template>
      </UCommandPalette>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
        <span>{{ pickText(locale, '↑↓ Navigieren · ↵ Öffnen', '↑↓ Navigate · ↵ Open') }}</span>
        <span>{{ pickText(locale, 'Esc Schließen', 'Esc Close') }}</span>
      </div>
    </template>
  </UModal>
</template>
