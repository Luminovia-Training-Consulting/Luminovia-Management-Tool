<script setup lang="ts">
import {
  ArrowRight,
  Bell,
  BookOpen,
  CalendarDays,
  Circle,
  Clock,
  Compass,
  House,
  Keyboard,
  Languages,
  MessageSquare,
  Monitor,
  Moon,
  PanelLeftClose,
  PanelLeftOpen,
  Search,
  Settings2,
  Sun,
  UserRound,
} from 'lucide-vue-next'
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch, type Component } from 'vue'
import { RouterLink } from 'vue-router'
import type { NavigationGroupData } from '~/components/molecules/NavigationGroup.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import type { HubRouteEntry } from '~/lib/navigation'
import { pickText, type AppLocale } from '~/lib/i18n'
import { categories, type SearchItem } from '~/lib/portal-search'
import { cn } from '~/lib/utils'

type Theme = 'light' | 'dark' | 'system'

interface PaletteItem {
  id: string
  label: string
  group: string
  kind: 'quick' | 'route' | 'action' | 'live' | 'search'
  to?: string
  icon: Component
  badge?: string
  subtitle?: string
  run?: () => void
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
const activeId = ref('')
const inputHost = shallowRef<HTMLElement | null>(null)
const listHost = shallowRef<HTMLElement | null>(null)
const liveResults = shallowRef<readonly SearchItem[]>([])
const liveLoading = ref(false)
let debounceTimer: ReturnType<typeof setTimeout> | undefined
let liveController: AbortController | undefined

const trimmedQuery = computed(() => query.value.trim())
const normalizedQuery = computed(() => trimmedQuery.value.toLocaleLowerCase(props.locale))

const textRecent = computed(() => pickText(props.locale, 'Zuletzt besucht', 'Recently visited'))
const textQuick = computed(() => pickText(props.locale, 'Schnellzugriffe', 'Quick access'))
const textActions = computed(() => pickText(props.locale, 'Aktionen', 'Actions'))
const textResults = computed(() => pickText(props.locale, 'Suchergebnisse', 'Search results'))
const textActiveBadge = computed(() => pickText(props.locale, 'Aktiv', 'Active'))
const textRecentBadge = computed(() => pickText(props.locale, 'Zuletzt', 'Recent'))

const permittedPaths = computed(() => {
  const allowed = new Set(props.groups.flatMap((group) => group.items.map((i) => i.to)))
  for (const hub of props.hubRoutes) allowed.add(hub.to)
  return allowed
})

const labelByPath = computed(() => {
  const map = new Map<string, { label: string; icon: Component }>()
  map.set(props.homeTo || '/', { label: pickText(props.locale, 'Startseite', 'Home'), icon: House })
  map.set('/notifications', {
    label: pickText(props.locale, 'Benachrichtigungen', 'Notifications'),
    icon: Bell,
  })
  if (props.searchEnabled)
    map.set('/search', { label: pickText(props.locale, 'Suche', 'Search'), icon: Search })
  for (const group of props.groups) {
    for (const item of group.items) map.set(item.to, { label: item.label, icon: item.icon ?? Circle })
  }
  for (const hub of props.hubRoutes) {
    if (!map.has(hub.to)) map.set(hub.to, { label: hub.label, icon: Compass })
  }
  return map
})

const recentItems = computed<readonly PaletteItem[]>(() => {
  if (normalizedQuery.value) return []
  const allowed = permittedPaths.value
  const list: PaletteItem[] = []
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
      kind: 'route',
      to: path,
      icon: Clock,
      badge: textRecentBadge.value,
    })
    if (list.length >= 4) break
  }
  return list
})

const quickLinks = computed<readonly PaletteItem[]>(() => {
  const allowed = permittedPaths.value
  const homePath = props.homeTo || '/'
  const items: PaletteItem[] = []
  if (allowed.has(homePath) || props.groups.length > 0) {
    items.push({
      id: 'quick:/',
      label: pickText(props.locale, 'Startseite', 'Home'),
      group: textQuick.value,
      kind: 'quick',
      to: homePath,
      icon: House,
    })
  }
  if (props.searchEnabled) {
    items.push({
      id: 'quick:/search',
      label: pickText(props.locale, 'Suche', 'Search'),
      group: textQuick.value,
      kind: 'quick',
      to: '/search',
      icon: Search,
    })
  }
  if (allowed.has('/calendar')) {
    items.push({
      id: 'quick:/calendar',
      label: pickText(props.locale, 'Kalender', 'Calendar'),
      group: textQuick.value,
      kind: 'quick',
      to: '/calendar',
      icon: CalendarDays,
    })
  }
  if (allowed.has('/courses')) {
    items.push({
      id: 'quick:/courses',
      label: pickText(props.locale, 'Kurse', 'Courses'),
      group: textQuick.value,
      kind: 'quick',
      to: '/courses',
      icon: BookOpen,
    })
  }
  if (props.searchEnabled && allowed.has('/communication')) {
    items.push({
      id: 'quick:/chat',
      label: 'Chats',
      group: textQuick.value,
      kind: 'quick',
      to: '/chat',
      icon: MessageSquare,
    })
  }
  items.push({
    id: 'quick:/notifications',
    label: pickText(props.locale, 'Benachrichtigungen', 'Notifications'),
    group: textQuick.value,
    kind: 'quick',
    to: '/notifications',
    icon: Bell,
  })
  if (allowed.has('/profile')) {
    items.push({
      id: 'quick:/profile',
      label: pickText(props.locale, 'Profil', 'Profile'),
      group: textQuick.value,
      kind: 'quick',
      to: '/profile',
      icon: UserRound,
    })
  }
  if (allowed.has('/settings')) {
    items.push({
      id: 'quick:/settings',
      label: pickText(props.locale, 'Einstellungen', 'Settings'),
      group: textQuick.value,
      kind: 'quick',
      to: '/settings',
      icon: Settings2,
    })
  }
  return items
})

const quickCommands = computed<readonly PaletteItem[]>(() => [
  {
    id: 'cmd:theme:light',
    label: pickText(props.locale, 'Farbschema: Hell', 'Colour scheme: Light'),
    group: textActions.value,
    kind: 'action',
    icon: Sun,
    badge: props.theme === 'light' ? textActiveBadge.value : undefined,
    run: () => emit('update:theme', 'light'),
  },
  {
    id: 'cmd:theme:dark',
    label: pickText(props.locale, 'Farbschema: Dunkel', 'Colour scheme: Dark'),
    group: textActions.value,
    kind: 'action',
    icon: Moon,
    badge: props.theme === 'dark' ? textActiveBadge.value : undefined,
    run: () => emit('update:theme', 'dark'),
  },
  {
    id: 'cmd:theme:system',
    label: pickText(props.locale, 'Farbschema: System', 'Colour scheme: System'),
    group: textActions.value,
    kind: 'action',
    icon: Monitor,
    badge: props.theme === 'system' ? textActiveBadge.value : undefined,
    run: () => emit('update:theme', 'system'),
  },
  {
    id: 'cmd:locale:de',
    label: pickText(props.locale, 'Sprache: Deutsch (DE)', 'Language: German (DE)'),
    group: textActions.value,
    kind: 'action',
    icon: Languages,
    badge: props.locale === 'de' ? textActiveBadge.value : undefined,
    run: () => emit('update:locale', 'de'),
  },
  {
    id: 'cmd:locale:en',
    label: pickText(props.locale, 'Sprache: English (EN)', 'Language: English (EN)'),
    group: textActions.value,
    kind: 'action',
    icon: Languages,
    badge: props.locale === 'en' ? textActiveBadge.value : undefined,
    run: () => emit('update:locale', 'en'),
  },
  {
    id: 'cmd:sidebar',
    label: props.collapsed
      ? pickText(props.locale, 'Seitenleiste ausklappen', 'Expand sidebar')
      : pickText(props.locale, 'Seitenleiste einklappen', 'Collapse sidebar'),
    group: textActions.value,
    kind: 'action',
    icon: props.collapsed ? PanelLeftOpen : PanelLeftClose,
    run: () => emit('toggleSidebar'),
  },
  {
    id: 'cmd:shortcuts',
    label: pickText(props.locale, 'Tastaturkürzel anzeigen', 'Show keyboard shortcuts'),
    group: textActions.value,
    kind: 'action',
    icon: Keyboard,
    run: () => emit('showShortcuts'),
  },
])

const routeEntries = computed<readonly PaletteItem[]>(() => {
  const recentSet = new Set(props.recentRoutes)
  const seen = new Set<string>()
  const entries: PaletteItem[] = []
  for (const group of props.groups) {
    for (const item of group.items) {
      seen.add(item.to)
      entries.push({
        id: `route:${item.to}`,
        label: item.label,
        group: group.label,
        kind: 'route',
        to: item.to,
        icon: item.icon ?? Circle,
        badge: item.active
          ? textActiveBadge.value
          : recentSet.has(item.to)
            ? textRecentBadge.value
            : undefined,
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
      kind: 'route',
      to: hub.to,
      icon: Compass,
      badge: recentSet.has(hub.to) ? textRecentBadge.value : undefined,
    })
  }
  return entries
})

const liveEntries = computed<readonly PaletteItem[]>(() =>
  liveResults.value.slice(0, 6).map((item) => ({
    id: `live:${item.kind}:${item.id}`,
    label: item.title,
    subtitle: item.detail || undefined,
    group: textResults.value,
    kind: 'live',
    to: item.url,
    icon: Search,
    badge: categories[item.kind],
  })),
)

const matchesQuery = (item: PaletteItem) => {
  const needle = normalizedQuery.value
  if (!needle) return true
  return (
    item.label.toLocaleLowerCase(props.locale).includes(needle) ||
    item.group.toLocaleLowerCase(props.locale).includes(needle) ||
    (item.to?.toLocaleLowerCase(props.locale).includes(needle) ?? false)
  )
}

const filteredQuick = computed(() => quickLinks.value.filter(matchesQuery))
const filteredCommands = computed(() => quickCommands.value.filter(matchesQuery))
const filteredRoutes = computed(() => {
  const excluded = new Set<string>()
  for (const item of filteredQuick.value) {
    if (item.to) excluded.add(item.to)
  }
  if (!normalizedQuery.value) {
    for (const item of recentItems.value) {
      if (item.to) excluded.add(item.to)
    }
  }
  return routeEntries.value.filter((item) => {
    if (!matchesQuery(item)) return false
    return !item.to || !excluded.has(item.to)
  })
})

const groupedRoutes = computed(() => {
  const buckets = new Map<string, PaletteItem[]>()
  for (const item of filteredRoutes.value) {
    const existing = buckets.get(item.group)
    if (existing) existing.push(item)
    else buckets.set(item.group, [item])
  }
  return Array.from(buckets.entries()).map(([label, items]) => ({ label, items }))
})

const searchEntry = computed<PaletteItem | undefined>(() => {
  if (!props.searchEnabled) return undefined
  return {
    id: 'action:search',
    label: pickText(props.locale, 'Im gesamten Portal suchen', 'Search the entire portal'),
    group: pickText(props.locale, 'Volltextsuche', 'Full-text search'),
    kind: 'search',
    icon: Search,
    badge: trimmedQuery.value ? trimmedQuery.value : undefined,
  }
})

const flatItems = computed<readonly PaletteItem[]>(() => {
  const list: PaletteItem[] = [
    ...recentItems.value,
    ...filteredQuick.value,
    ...liveEntries.value,
    ...filteredRoutes.value,
    ...filteredCommands.value,
  ]
  if (searchEntry.value) list.push(searchEntry.value)
  return list
})

const activeItem = computed<PaletteItem | undefined>(
  () => flatItems.value.find((item) => item.id === activeId.value) ?? flatItems.value[0],
)

function isActive(id: string) {
  return activeItem.value?.id === id
}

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

function focusSearchInput() {
  inputHost.value?.querySelector('input')?.focus({ preventScroll: true })
}

function onOpenAutoFocus(event: Event) {
  event.preventDefault()
  focusSearchInput()
  if (!inputHost.value?.querySelector('input')) {
    void nextTick(() => {
      if (props.open) focusSearchInput()
    })
  }
}

onBeforeUnmount(() => {
  cancelLiveSearch()
})

watch(
  () => props.open,
  (open) => {
    if (open) {
      query.value = ''
      activeId.value = ''
      liveResults.value = []
      cancelLiveSearch()
    } else {
      cancelLiveSearch()
    }
  },
)

watch(normalizedQuery, () => {
  activeId.value = flatItems.value[0]?.id ?? ''
})

watch(flatItems, (list) => {
  if (!list.length) {
    activeId.value = ''
  } else if (!activeId.value || !list.some((item) => item.id === activeId.value)) {
    activeId.value = list[0]!.id
  }
})

function findOptionElement(id: string): HTMLElement | undefined {
  const nodes = listHost.value?.querySelectorAll<HTMLElement>('[data-palette-id]')
  if (!nodes) return undefined
  for (const node of nodes) {
    if (node.dataset.paletteId === id) return node
  }
  return undefined
}

function move(delta: number) {
  const list = flatItems.value
  if (!list.length) return
  const currentIdx = list.findIndex((item) => item.id === activeItem.value?.id)
  const nextIdx = ((currentIdx === -1 ? 0 : currentIdx) + delta + list.length) % list.length
  const next = list[nextIdx]
  if (!next) return
  activeId.value = next.id
  void nextTick(() => {
    findOptionElement(next.id)?.scrollIntoView({ block: 'nearest' })
  })
}

function onLinkClick(event: MouseEvent, to?: string) {
  if (!to || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return
  emit('update:open', false)
  emit('follow', to)
}

function runCommand(item: PaletteItem) {
  emit('update:open', false)
  item.run?.()
}

function executeSearch() {
  emit('update:open', false)
  emit('search', trimmedQuery.value)
}

function activateCurrent() {
  const target = activeItem.value
  if (!target) {
    if (searchEntry.value) executeSearch()
    return
  }
  if (target.kind === 'search') {
    executeSearch()
    return
  }
  if (target.kind === 'action') {
    runCommand(target)
    return
  }
  const el = findOptionElement(target.id)
  if (el) {
    el.click()
    return
  }
  if (target.to) {
    emit('update:open', false)
    emit('follow', target.to)
  }
}
</script>

<template>
  <Dialog
    :open="props.open"
    :title="pickText(locale, 'Schnellsuche', 'Quick search')"
    :description="
      pickText(
        locale,
        'Zu Bereichen springen, Aktionen ausführen oder das Portal durchsuchen.',
        'Jump to sections, run actions or search the portal.',
      )
    "
    class="w-[min(38rem,calc(100%-2rem))]"
    body-class="flex min-h-0 flex-1 flex-col gap-3 overflow-hidden p-5"
    @open-auto-focus="onOpenAutoFocus"
    @update:open="emit('update:open', $event)"
  >
    <div class="flex min-h-0 flex-1 flex-col gap-4">
      <div ref="inputHost" class="relative shrink-0">
        <Search
          class="pointer-events-none absolute top-1/2 left-3.5 size-4 -translate-y-1/2 text-muted-foreground"
          aria-hidden="true"
        />
        <Input
          v-model="query"
          type="search"
          maxlength="100"
          autocomplete="off"
          :placeholder="
            pickText(locale, 'Bereich, Aktion oder Inhalt suchen …', 'Search section, action or content …')
          "
          :aria-label="pickText(locale, 'Befehle und Bereiche filtern', 'Filter commands and sections')"
          class="pl-10"
          @keydown.down.prevent="move(1)"
          @keydown.up.prevent="move(-1)"
          @keydown.enter.prevent="activateCurrent"
        />
      </div>

      <div
        ref="listHost"
        class="grid min-h-0 flex-1 content-start gap-4 overflow-y-auto overscroll-contain pr-1"
        role="listbox"
        :aria-label="pickText(locale, 'Suchvorschläge', 'Search suggestions')"
      >
        <section v-if="recentItems.length" class="grid gap-1" :aria-label="textRecent">
          <h3 class="px-2 text-[0.6875rem] font-semibold tracking-[0.14em] text-muted-foreground uppercase">
            {{ textRecent }}
          </h3>
          <Button
            v-for="item in recentItems"
            :key="item.id"
            as-child
            variant="ghost"
            :class="
              cn(
                'h-auto min-h-10 w-full justify-start gap-3 rounded-xl px-3 py-2 text-left text-sm font-medium',
                isActive(item.id) && 'bg-accent text-accent-foreground',
              )
            "
          >
            <RouterLink
              :to="item.to ?? homeTo"
              role="option"
              :aria-selected="isActive(item.id)"
              :data-palette-id="item.id"
              @mouseenter="activeId = item.id"
              @click="onLinkClick($event, item.to)"
            >
              <span
                class="grid size-7 shrink-0 place-items-center rounded-lg bg-surface-muted text-muted-foreground"
                aria-hidden="true"
              >
                <component :is="item.icon" class="size-4" />
              </span>
              <span class="min-w-0 flex-1 truncate">{{ item.label }}</span>
              <ArrowRight class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
            </RouterLink>
          </Button>
        </section>

        <section v-if="filteredQuick.length" class="grid gap-1.5" :aria-label="textQuick">
          <h3 class="px-2 text-[0.6875rem] font-semibold tracking-[0.14em] text-muted-foreground uppercase">
            {{ textQuick }}
          </h3>
          <div class="grid gap-1 sm:grid-cols-2">
            <Button
              v-for="item in filteredQuick"
              :key="item.id"
              as-child
              variant="ghost"
              :class="
                cn(
                  'h-auto min-h-10 w-full justify-start gap-2.5 rounded-xl px-3 py-2 text-left text-sm font-medium',
                  isActive(item.id) && 'bg-accent text-accent-foreground',
                )
              "
            >
              <RouterLink
                :to="item.to ?? homeTo"
                role="option"
                :aria-selected="isActive(item.id)"
                :data-palette-id="item.id"
                @mouseenter="activeId = item.id"
                @click="onLinkClick($event, item.to)"
              >
                <span
                  class="grid size-7 shrink-0 place-items-center rounded-lg bg-primary/10 text-primary"
                  aria-hidden="true"
                >
                  <component :is="item.icon" class="size-4" />
                </span>
                <span class="min-w-0 flex-1 truncate">{{ item.label }}</span>
              </RouterLink>
            </Button>
          </div>
        </section>

        <section
          v-if="liveLoading || liveEntries.length"
          class="grid gap-1"
          :aria-label="pickText(locale, 'Live-Suchergebnisse', 'Live search results')"
        >
          <div class="flex items-center justify-between px-2">
            <h3 class="text-[0.6875rem] font-semibold tracking-[0.14em] text-muted-foreground uppercase">
              {{ textResults }}
            </h3>
            <span v-if="liveLoading" role="status" class="text-[0.6875rem] text-muted-foreground">
              {{ pickText(locale, 'Suche läuft …', 'Searching …') }}
            </span>
          </div>
          <Button
            v-for="item in liveEntries"
            :key="item.id"
            as-child
            variant="ghost"
            :class="
              cn(
                'h-auto min-h-10 w-full justify-start gap-3 rounded-xl px-3 py-2 text-left text-sm font-medium',
                isActive(item.id) && 'bg-accent text-accent-foreground',
              )
            "
          >
            <RouterLink
              :to="item.to ?? '/search'"
              role="option"
              :aria-selected="isActive(item.id)"
              :data-palette-id="item.id"
              @mouseenter="activeId = item.id"
              @click="onLinkClick($event, item.to)"
            >
              <span
                class="grid size-7 shrink-0 place-items-center rounded-lg bg-primary/10 text-primary"
                aria-hidden="true"
              >
                <component :is="item.icon" class="size-4" />
              </span>
              <span class="min-w-0 flex-1">
                <span class="block truncate">{{ item.label }}</span>
                <span v-if="item.subtitle" class="block truncate text-xs font-normal text-muted-foreground">
                  {{ item.subtitle }}
                </span>
              </span>
              <Badge v-if="item.badge" variant="secondary">{{ item.badge }}</Badge>
              <ArrowRight class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
            </RouterLink>
          </Button>
        </section>

        <section
          v-for="group in groupedRoutes"
          :key="group.label"
          class="grid gap-1"
          :aria-label="group.label"
        >
          <h3 class="px-2 text-[0.6875rem] font-semibold tracking-[0.14em] text-muted-foreground uppercase">
            {{ group.label }}
          </h3>
          <Button
            v-for="item in group.items"
            :key="item.id"
            as-child
            variant="ghost"
            :class="
              cn(
                'h-auto min-h-10 w-full justify-start gap-3 rounded-xl px-3 py-2 text-left text-sm font-medium',
                isActive(item.id) && 'bg-accent text-accent-foreground',
              )
            "
          >
            <RouterLink
              :to="item.to ?? homeTo"
              role="option"
              :aria-selected="isActive(item.id)"
              :data-palette-id="item.id"
              @mouseenter="activeId = item.id"
              @click="onLinkClick($event, item.to)"
            >
              <span
                class="grid size-7 shrink-0 place-items-center rounded-lg bg-surface-muted text-muted-foreground"
                aria-hidden="true"
              >
                <component :is="item.icon" class="size-4" />
              </span>
              <span class="min-w-0 flex-1 truncate">{{ item.label }}</span>
              <Badge v-if="item.badge" :variant="item.badge === textActiveBadge ? 'default' : 'secondary'">
                {{ item.badge }}
              </Badge>
              <ArrowRight class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
            </RouterLink>
          </Button>
        </section>

        <section v-if="filteredCommands.length" class="grid gap-1" :aria-label="textActions">
          <h3 class="px-2 text-[0.6875rem] font-semibold tracking-[0.14em] text-muted-foreground uppercase">
            {{ textActions }}
          </h3>
          <Button
            v-for="item in filteredCommands"
            :key="item.id"
            type="button"
            variant="ghost"
            role="option"
            :aria-selected="isActive(item.id)"
            :data-palette-id="item.id"
            :class="
              cn(
                'h-auto min-h-10 w-full justify-start gap-3 rounded-xl px-3 py-2 text-left text-sm font-medium',
                isActive(item.id) && 'bg-accent text-accent-foreground',
              )
            "
            @mouseenter="activeId = item.id"
            @click="runCommand(item)"
          >
            <span
              class="grid size-7 shrink-0 place-items-center rounded-lg bg-surface-muted text-muted-foreground"
              aria-hidden="true"
            >
              <component :is="item.icon" class="size-4" />
            </span>
            <span class="min-w-0 flex-1 truncate">{{ item.label }}</span>
            <Badge v-if="item.badge" variant="default">{{ item.badge }}</Badge>
          </Button>
        </section>

        <p
          v-if="
            !recentItems.length &&
            !filteredQuick.length &&
            !filteredRoutes.length &&
            !filteredCommands.length &&
            !liveEntries.length &&
            !liveLoading
          "
          class="rounded-xl border border-hairline bg-surface-muted/40 px-4 py-3 text-sm text-muted-foreground"
        >
          {{ pickText(locale, 'Kein passender Bereich gefunden.', 'No matching section found.') }}
        </p>

        <div v-if="searchEntry" class="border-t border-hairline pt-3">
          <Button
            type="button"
            variant="outline"
            role="option"
            :aria-selected="isActive(searchEntry.id)"
            :data-palette-id="searchEntry.id"
            :class="
              cn(
                'h-auto min-h-11 w-full justify-start gap-3 rounded-xl px-3 py-2.5 text-left text-sm font-semibold',
                isActive(searchEntry.id) && 'border-primary/40 bg-accent text-foreground',
              )
            "
            @mouseenter="activeId = searchEntry.id"
            @click="executeSearch"
          >
            <Search class="size-4 shrink-0 text-primary" aria-hidden="true" />
            <span class="min-w-0 flex-1 truncate">{{ searchEntry.label }}</span>
            <Badge v-if="searchEntry.badge" variant="tone" class="max-w-40 truncate">
              {{ searchEntry.badge }}
            </Badge>
            <ArrowRight class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
          </Button>
        </div>
      </div>
    </div>

    <template #footer>
      <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
        <span>{{ pickText(locale, '↑↓ Navigieren · ↵ Öffnen', '↑↓ Navigate · ↵ Open') }}</span>
        <span>{{ pickText(locale, 'Esc Schließen', 'Esc Close') }}</span>
      </div>
    </template>
  </Dialog>
</template>
