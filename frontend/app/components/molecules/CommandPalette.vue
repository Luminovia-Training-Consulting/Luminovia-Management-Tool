<script setup lang="ts">
import {
  ArrowRight,
  Bell,
  BookOpen,
  CalendarDays,
  Circle,
  House,
  MessageSquare,
  Search,
  Settings2,
  UserRound,
} from 'lucide-vue-next'
import { computed, nextTick, onMounted, ref, shallowRef, watch, type Component } from 'vue'
import { RouterLink } from 'vue-router'
import type { NavigationGroupData } from '~/components/molecules/NavigationGroup.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Dialog from '~/components/ui/Dialog.vue'
import Input from '~/components/ui/Input.vue'
import { cn } from '~/lib/utils'

interface PaletteItem {
  id: string
  label: string
  group: string
  kind: 'quick' | 'route' | 'search'
  to?: string
  icon: Component
  badge?: string
}

const props = withDefaults(
  defineProps<{
    open: boolean
    groups: readonly NavigationGroupData[]
    homeTo?: string
    searchEnabled?: boolean
  }>(),
  {
    homeTo: '/',
    searchEnabled: false,
  },
)

const emit = defineEmits<{
  'update:open': [value: boolean]
  navigate: [to: string]
  search: [term: string]
}>()

const query = ref('')
const activeIndex = ref(0)
const recentRoutes = shallowRef<readonly string[]>([])
const inputHost = shallowRef<HTMLElement | null>(null)
const listHost = shallowRef<HTMLElement | null>(null)

const trimmedQuery = computed(() => query.value.trim())
const normalizedQuery = computed(() => trimmedQuery.value.toLocaleLowerCase('de'))

const permittedPaths = computed(() => new Set(props.groups.flatMap((group) => group.items.map((i) => i.to))))

watch(
  permittedPaths,
  (allowed) => {
    recentRoutes.value = recentRoutes.value.filter(
      (path) => path === props.homeTo || path === '/notifications' || allowed.has(path),
    )
  },
  { flush: 'sync' },
)

const quickActions = computed<readonly PaletteItem[]>(() => {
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

const routeEntries = computed<readonly PaletteItem[]>(() => {
  const recentSet = new Set(recentRoutes.value)
  return props.groups.flatMap((group) =>
    group.items.map((item) => ({
      id: `route:${item.to}`,
      label: item.label,
      group: group.label,
      kind: 'route' as const,
      to: item.to,
      icon: item.icon ?? Circle,
      badge: item.active ? 'Aktiv' : recentSet.has(item.to) ? 'Zuletzt' : undefined,
    })),
  )
})

const matchesQuery = (item: PaletteItem) => {
  const needle = normalizedQuery.value
  if (!needle) return true
  return (
    item.label.toLocaleLowerCase('de').includes(needle) ||
    item.group.toLocaleLowerCase('de').includes(needle) ||
    (item.to?.toLocaleLowerCase('de').includes(needle) ?? false)
  )
}

const filteredQuick = computed(() => quickActions.value.filter(matchesQuery))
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
  const list: PaletteItem[] = [...filteredQuick.value, ...filteredRoutes.value]
  if (searchEntry.value) list.push(searchEntry.value)
  return list
})

const indexById = computed(() => {
  const map = new Map<string, number>()
  flatItems.value.forEach((item, index) => map.set(item.id, index))
  return map
})

async function focusInput() {
  query.value = ''
  activeIndex.value = 0
  await nextTick()
  if (!props.open) return
  inputHost.value?.querySelector('input')?.focus({ preventScroll: true })
}

onMounted(() => {
  if (props.open) void focusInput()
})

watch(
  () => props.open,
  (open) => {
    if (open) void focusInput()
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

function recordRecent(to: string) {
  recentRoutes.value = [to, ...recentRoutes.value.filter((entry) => entry !== to)].slice(0, 4)
}

function onLinkClick(event: MouseEvent, to?: string) {
  if (!to || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return
  recordRecent(to)
  emit('update:open', false)
  emit('navigate', to)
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
    description="Zu Bereichen springen oder das gesamte Portal durchsuchen."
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
          placeholder="Bereich oder Schnellzugriff suchen …"
          aria-label="Befehle und Bereiche filtern"
          class="pl-10"
          @keydown.down.prevent="move(1)"
          @keydown.up.prevent="move(-1)"
          @keydown.enter.prevent="activateCurrent"
        />
      </div>

      <div ref="listHost" class="grid gap-4" role="listbox" aria-label="Suchvorschläge">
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

        <p
          v-if="!filteredQuick.length && !filteredRoutes.length"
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
