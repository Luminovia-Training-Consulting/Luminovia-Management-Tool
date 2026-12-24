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
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch, type Component } from 'vue'
import { RouterLink } from 'vue-router'
import type { NavigationGroupData } from '~/components/molecules/NavigationGroup.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import type { AppLocale } from '~/lib/i18n'
import type { HubRouteEntry } from '~/lib/navigation'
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
const activeIndex = ref(0)
const inputHost = shallowRef<HTMLElement | null>(null)
const listHost = shallowRef<HTMLElement | null>(null)
const liveResults = shallowRef<readonly SearchItem[]>([])
const liveLoading = ref(false)
let debounceTimer: ReturnType<typeof setTimeout> | undefined
let liveController: AbortController | undefined

const trimmedQuery = computed(() => query.value.trim())
const normalizedQuery = computed(() => trimmedQuery.value.toLocaleLowerCase('de'))

const permittedPaths = computed(() => {
  const allowed = new Set(props.groups.flatMap((group) => group.items.map((i) => i.to)))
  for (const hub of props.hubRoutes) allowed.add(hub.to)
  return allowed
})

const labelByPath = computed(() => {
  const map = new Map<string, { label: string; icon: Component }>()
  map.set(props.homeTo || '/', { label: 'Startseite', icon: House })
  map.set('/notifications', { label: 'Benachrichtigungen', icon: Bell })
  if (props.searchEnabled) map.set('/search', { label: 'Suche', icon: Search })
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
      group: 'Zuletzt besucht',
      kind: 'route',
      to: path,
      icon: Clock,
      badge: 'Zuletzt',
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
      label: 'Startseite',
      group: 'Schnellzugriffe',
      kind: 'quick',
      to: homePath,
      icon: House,
    })
  }
  if (props.searchEnabled) {
    items.push({
      id: 'quick:/search',
      label: 'Suche',
      group: 'Schnellzugriffe',
      kind: 'quick',
      to: '/search',
      icon: Search,
    })
  }
  if (allowed.has('/calendar')) {
    items.push({
      id: 'quick:/calendar',
      label: 'Kalender',
      group: 'Schnellzugriffe',
      kind: 'quick',
      to: '/calendar',
      icon: CalendarDays,
    })
  }
  if (allowed.has('/courses')) {
    items.push({
      id: 'quick:/courses',
      label: 'Kurse',
      group: 'Schnellzugriffe',
      kind: 'quick',
      to: '/courses',
      icon: BookOpen,
    })
  }
  if (props.searchEnabled && allowed.has('/communication')) {
    items.push({
      id: 'quick:/chat',
      label: 'Chats',
      group: 'Schnellzugriffe',
      kind: 'quick',
      to: '/chat',
      icon: MessageSquare,
    })
  }
  items.push({
    id: 'quick:/notifications',
    label: 'Benachrichtigungen',
    group: 'Schnellzugriffe',
    kind: 'quick',
    to: '/notifications',
    icon: Bell,
  })
  if (allowed.has('/profile')) {
    items.push({
      id: 'quick:/profile',
      label: 'Profil',
      group: 'Schnellzugriffe',
      kind: 'quick',
      to: '/profile',
      icon: UserRound,
    })
  }
  if (allowed.has('/settings')) {
    items.push({
      id: 'quick:/settings',
      label: 'Einstellungen',
      group: 'Schnellzugriffe',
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
    label: 'Farbschema: Hell',
    group: 'Aktionen',
    kind: 'action',
    icon: Sun,
    badge: props.theme === 'light' ? 'Aktiv' : undefined,
    run: () => emit('update:theme', 'light'),
  },
  {
    id: 'cmd:theme:dark',
    label: 'Farbschema: Dunkel',
    group: 'Aktionen',
    kind: 'action',
    icon: Moon,
    badge: props.theme === 'dark' ? 'Aktiv' : undefined,
    run: () => emit('update:theme', 'dark'),
  },
  {
    id: 'cmd:theme:system',
    label: 'Farbschema: System',
    group: 'Aktionen',
    kind: 'action',
    icon: Monitor,
    badge: props.theme === 'system' ? 'Aktiv' : undefined,
    run: () => emit('update:theme', 'system'),
  },
  {
    id: 'cmd:locale:de',
    label: 'Sprache: Deutsch (DE)',
    group: 'Aktionen',
    kind: 'action',
    icon: Languages,
    badge: props.locale === 'de' ? 'Aktiv' : undefined,
    run: () => emit('update:locale', 'de'),
  },
  {
    id: 'cmd:locale:en',
    label: 'Sprache: English (EN)',
    group: 'Aktionen',
    kind: 'action',
    icon: Languages,
    badge: props.locale === 'en' ? 'Aktiv' : undefined,
    run: () => emit('update:locale', 'en'),
  },
  {
    id: 'cmd:sidebar',
    label: props.collapsed ? 'Seitenleiste ausklappen' : 'Seitenleiste einklappen',
    group: 'Aktionen',
    kind: 'action',
    icon: props.collapsed ? PanelLeftOpen : PanelLeftClose,
    run: () => emit('toggleSidebar'),
  },
  {
    id: 'cmd:shortcuts',
    label: 'Tastaturkürzel anzeigen',
    group: 'Aktionen',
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
        badge: item.active ? 'Aktiv' : recentSet.has(item.to) ? 'Zuletzt' : undefined,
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
      badge: recentSet.has(hub.to) ? 'Zuletzt' : undefined,
    })
  }
  return entries
})

const liveEntries = computed<readonly PaletteItem[]>(() =>
  liveResults.value.slice(0, 6).map((item) => ({
    id: `live:${item.kind}:${item.id}`,
    label: item.title,
    subtitle: item.detail || undefined,
    group: 'Suchergebnisse',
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
    item.label.toLocaleLowerCase('de').includes(needle) ||
    item.group.toLocaleLowerCase('de').includes(needle) ||
    (item.to?.toLocaleLowerCase('de').includes(needle) ?? false)
  )
}

const filteredQuick = computed(() => quickLinks.value.filter(matchesQuery))
const filteredCommands = computed(() => quickCommands.value.filter(matchesQuery))
const filteredRoutes = computed(() => {
  const seenQuick = new Set(filteredQuick.value.map((item) => item.to))
  return routeEntries.value.filter((item) => {
    if (!matchesQuery(item)) return false
    return !normalizedQuery.value || !seenQuick.has(item.to)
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
    label: 'Im gesamten Portal suchen',
    group: 'Volltextsuche',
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

const indexById = computed(() => {
  const map = new Map<string, number>()
  flatItems.value.forEach((item, index) => map.set(item.id, index))
  return map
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

async function focusInput() {
  query.value = ''
  activeIndex.value = 0
  liveResults.value = []
  cancelLiveSearch()
  await nextTick()
  if (!props.open) return
  inputHost.value?.querySelector('input')?.focus({ preventScroll: true })
}

onMounted(() => {
  if (props.open) void focusInput()
})

onBeforeUnmount(() => {
  cancelLiveSearch()
})

watch(
  () => props.open,
  (open) => {
    if (open) void focusInput()
    else cancelLiveSearch()
  },
)

watch(normalizedQuery, () => {
  activeIndex.value = 0
})

watch(flatItems, (list) => {
  if (!list.length) activeIndex.value = 0
  else if (activeIndex.value >= list.length) activeIndex.value = list.length - 1
})

function move(delta: number) {
  const count = flatItems.value.length
  if (!count) return
  activeIndex.value = (activeIndex.value + delta + count) % count
  void nextTick(() => {
    listHost.value
      ?.querySelector<HTMLElement>(`[data-palette-index="${activeIndex.value}"]`)
      ?.scrollIntoView({ block: 'nearest' })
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
  const el = listHost.value?.querySelector<HTMLElement>(`[data-palette-index="${activeIndex.value}"]`)
  if (el) {
    el.click()
    return
  }
  if (searchEntry.value) executeSearch()
}
</script>

<template>
  <Dialog
    :open="props.open"
    title="Schnellsuche"
    description="Zu Bereichen springen, Aktionen ausführen oder das Portal durchsuchen."
    class="w-[min(38rem,calc(100%-2rem))]"
    @update:open="emit('update:open', $event)"
  >
    <div class="grid gap-4">
      <div ref="inputHost" class="relative">
        <Search
          class="pointer-events-none absolute top-1/2 left-3.5 size-4 -translate-y-1/2 text-muted-foreground"
          aria-hidden="true"
        />
        <Input
          v-model="query"
          type="search"
          maxlength="100"
          autocomplete="off"
          placeholder="Bereich, Aktion oder Inhalt suchen …"
          aria-label="Befehle und Bereiche filtern"
          class="pl-10"
          @keydown.down.prevent="move(1)"
          @keydown.up.prevent="move(-1)"
          @keydown.enter.prevent="activateCurrent"
        />
      </div>

      <div
        ref="listHost"
        class="grid max-h-[60vh] gap-4 overflow-y-auto pr-1"
        role="listbox"
        aria-label="Suchvorschläge"
      >
        <section v-if="recentItems.length" class="grid gap-1" aria-label="Zuletzt besucht">
          <h3 class="px-2 text-[0.6875rem] font-semibold tracking-[0.14em] text-muted-foreground uppercase">
            Zuletzt besucht
          </h3>
          <Button
            v-for="item in recentItems"
            :key="item.id"
            as-child
            variant="ghost"
            :class="
              cn(
                'h-auto min-h-10 w-full justify-start gap-3 rounded-xl px-3 py-2 text-left text-sm font-medium',
                activeIndex === indexById.get(item.id) && 'bg-accent text-accent-foreground',
              )
            "
          >
            <RouterLink
              :to="item.to ?? homeTo"
              role="option"
              :aria-selected="activeIndex === indexById.get(item.id)"
              :data-palette-index="indexById.get(item.id)"
              @mouseenter="activeIndex = indexById.get(item.id) ?? 0"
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

        <section v-if="filteredQuick.length" class="grid gap-1.5" aria-label="Schnellzugriffe">
          <h3 class="px-2 text-[0.6875rem] font-semibold tracking-[0.14em] text-muted-foreground uppercase">
            Schnellzugriffe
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
                  activeIndex === indexById.get(item.id) && 'bg-accent text-accent-foreground',
                )
              "
            >
              <RouterLink
                :to="item.to ?? homeTo"
                role="option"
                :aria-selected="activeIndex === indexById.get(item.id)"
                :data-palette-index="indexById.get(item.id)"
                @mouseenter="activeIndex = indexById.get(item.id) ?? 0"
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

        <section v-if="liveLoading || liveEntries.length" class="grid gap-1" aria-label="Live-Suchergebnisse">
          <div class="flex items-center justify-between px-2">
            <h3 class="text-[0.6875rem] font-semibold tracking-[0.14em] text-muted-foreground uppercase">
              Suchergebnisse
            </h3>
            <span v-if="liveLoading" role="status" class="text-[0.6875rem] text-muted-foreground">
              Suche läuft …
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
                activeIndex === indexById.get(item.id) && 'bg-accent text-accent-foreground',
              )
            "
          >
            <RouterLink
              :to="item.to ?? '/search'"
              role="option"
              :aria-selected="activeIndex === indexById.get(item.id)"
              :data-palette-index="indexById.get(item.id)"
              @mouseenter="activeIndex = indexById.get(item.id) ?? 0"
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
                activeIndex === indexById.get(item.id) && 'bg-accent text-accent-foreground',
              )
            "
          >
            <RouterLink
              :to="item.to ?? homeTo"
              role="option"
              :aria-selected="activeIndex === indexById.get(item.id)"
              :data-palette-index="indexById.get(item.id)"
              @mouseenter="activeIndex = indexById.get(item.id) ?? 0"
              @click="onLinkClick($event, item.to)"
            >
              <span
                class="grid size-7 shrink-0 place-items-center rounded-lg bg-surface-muted text-muted-foreground"
                aria-hidden="true"
              >
                <component :is="item.icon" class="size-4" />
              </span>
              <span class="min-w-0 flex-1 truncate">{{ item.label }}</span>
              <Badge v-if="item.badge" :variant="item.badge === 'Aktiv' ? 'default' : 'secondary'">
                {{ item.badge }}
              </Badge>
              <ArrowRight class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
            </RouterLink>
          </Button>
        </section>

        <section v-if="filteredCommands.length" class="grid gap-1" aria-label="Aktionen">
          <h3 class="px-2 text-[0.6875rem] font-semibold tracking-[0.14em] text-muted-foreground uppercase">
            Aktionen
          </h3>
          <Button
            v-for="item in filteredCommands"
            :key="item.id"
            type="button"
            variant="ghost"
            role="option"
            :aria-selected="activeIndex === indexById.get(item.id)"
            :data-palette-index="indexById.get(item.id)"
            :class="
              cn(
                'h-auto min-h-10 w-full justify-start gap-3 rounded-xl px-3 py-2 text-left text-sm font-medium',
                activeIndex === indexById.get(item.id) && 'bg-accent text-accent-foreground',
              )
            "
            @mouseenter="activeIndex = indexById.get(item.id) ?? 0"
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
          Kein passender Bereich gefunden.
        </p>

        <div v-if="searchEntry" class="border-t border-hairline pt-3">
          <Button
            type="button"
            variant="outline"
            role="option"
            :aria-selected="activeIndex === indexById.get(searchEntry.id)"
            :data-palette-index="indexById.get(searchEntry.id)"
            :class="
              cn(
                'h-auto min-h-11 w-full justify-start gap-3 rounded-xl px-3 py-2.5 text-left text-sm font-semibold',
                activeIndex === indexById.get(searchEntry.id) &&
                  'border-primary/40 bg-accent text-foreground',
              )
            "
            @mouseenter="activeIndex = indexById.get(searchEntry.id) ?? 0"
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
        <span>↑↓ Navigieren · ↵ Öffnen</span>
        <span>Esc Schließen</span>
      </div>
    </template>
  </Dialog>
</template>
