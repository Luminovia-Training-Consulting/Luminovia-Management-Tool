<script setup lang="ts">
import {
  ChevronLeft,
  Circle,
  House,
  Keyboard,
  Menu,
  PanelLeftClose,
  PanelLeftOpen,
  Search,
  Wifi,
  WifiOff,
} from 'lucide-vue-next'
import {
  computed,
  defineAsyncComponent,
  nextTick,
  onBeforeUnmount,
  onMounted,
  onUnmounted,
  ref,
  watch,
} from 'vue'
import { RouterLink } from 'vue-router'
import ShellNavigation from '~/components/organisms/ShellNavigation.vue'
import type { NavigationGroupData, NavigationItem } from '~/components/molecules/NavigationGroup.vue'
import HeaderSearch from '~/components/molecules/HeaderSearch.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Sheet from '~/components/ui/Sheet.vue'
import Skeleton from '~/components/ui/Skeleton.vue'
import Toast from '~/components/ui/Toast.vue'
import { useToast } from '~/composables/useToast'
import { pickText, type AppLocale } from '~/lib/i18n'
import type { HubRouteEntry } from '~/lib/navigation'
import type { SearchItem } from '~/lib/portal-search'
import { cn } from '~/lib/utils'

const CommandPalette = defineAsyncComponent(() => import('~/components/molecules/CommandPalette.vue'))
const ShortcutsDialog = defineAsyncComponent(() => import('~/components/organisms/ShortcutsDialog.vue'))

type Theme = 'light' | 'dark' | 'system'
const props = withDefaults(
  defineProps<{
    groups: readonly NavigationGroupData[]
    footerItems?: readonly NavigationItem[]
    hubRoutes?: readonly HubRouteEntry[]
    recentRoutes?: readonly string[]
    title: string
    subtitle?: string
    parentLink?: { to: string; label: string } | null
    build: string | number
    brand?: string
    /** Logo shown next to the brand name; defaults to the static Luminovia mark. */
    brandLogo?: string
    collapsed?: boolean
    mobileOpen?: boolean
    theme?: Theme
    locale?: AppLocale
    /** Target of the header home button. */
    homeTo?: string
    /** Current route full path supplied by the root layout to close the mobile drawer on commit. */
    currentPath?: string
    /** Show the global "Im Portal suchen" bar on desktop. */
    search?: boolean
    /** Show an Abmelden action in the navigation footer (especially mobile drawer). */
    showSignOut?: boolean
    signingOut?: boolean
    authNotice?: string
    /** Render a non-interactive chrome skeleton while initial session state resolves. */
    booting?: boolean
    searchLive?: (term: string, signal: AbortSignal) => Promise<readonly SearchItem[]>
  }>(),
  {
    footerItems: () => [],
    hubRoutes: () => [],
    recentRoutes: () => [],
    parentLink: null,
    brand: 'Luminovia',
    brandLogo: '/brand/luminovia-logo-mark-160.webp',
    collapsed: false,
    mobileOpen: false,
    theme: 'system',
    locale: 'de',
    homeTo: '/',
    currentPath: '',
    search: false,
    showSignOut: false,
    signingOut: false,
    authNotice: '',
    booting: false,
  },
)
const emit = defineEmits<{
  'update:collapsed': [value: boolean]
  'update:mobileOpen': [value: boolean]
  'update:theme': [value: Theme]
  'update:locale': [value: AppLocale]
  navigate: [to: string]
  search: [term: string]
  signOut: []
}>()

const { toasts, dismiss: dismissToast } = useToast()

const main = ref<HTMLElement>()
const paletteOpen = ref(false)
const paletteLoaded = ref(false)
const shortcutsOpen = ref(false)
const shortcutsLoaded = ref(false)
const isOnline = ref(true)
const reconnected = ref(false)
let reconnectTimer: ReturnType<typeof setTimeout> | undefined

watch(
  paletteOpen,
  (open) => {
    if (open) {
      paletteLoaded.value = true
      shortcutsOpen.value = false
    }
  },
  { flush: 'sync' },
)
const navigation = computed(() => ({
  groups: props.groups,
  footerItems: props.footerItems,
  build: props.build,
  locale: props.locale,
  showSignOut: props.showSignOut,
  signingOut: props.signingOut,
}))

const bottomNavPriority = [
  '/',
  '/learning',
  '/calendar',
  '/timetable',
  '/courses',
  '/jobs',
  '/lms',
  '/communication',
  '/analytics/learning',
  '/finance',
  '/client/finance',
  '/admin/finance',
  '/settings',
] as const

const bottomNavShortLabels: Record<string, readonly [string, string]> = {
  '/': ['Start', 'Home'],
  '/learning': ['Kurse', 'Courses'],
  '/calendar': ['Kalender', 'Calendar'],
  '/timetable': ['Plan', 'Schedule'],
  '/courses': ['Kurse', 'Courses'],
  '/jobs': ['Jobs', 'Jobs'],
  '/lms': ['Lernen', 'Learn'],
  '/communication': ['Chats', 'Chats'],
  '/analytics/learning': ['Fortschritt', 'Progress'],
  '/finance': ['Finanzen', 'Finance'],
  '/client/finance': ['Finanzen', 'Finance'],
  '/admin/finance': ['Finanzen', 'Finance'],
  '/settings': ['Konto', 'Account'],
}

const mobileBottomItems = computed<readonly (NavigationItem & { shortLabel: string })[]>(() => {
  const byPath = new Map<string, NavigationItem>()
  for (const group of props.groups) {
    for (const item of group.items) byPath.set(item.to, item)
  }
  const picked: (NavigationItem & { shortLabel: string })[] = []
  for (const candidate of bottomNavPriority) {
    const match = byPath.get(candidate)
    if (match) {
      const pair = bottomNavShortLabels[match.to]
      picked.push({
        ...match,
        shortLabel: pair ? pickText(props.locale, pair[0], pair[1]) : match.label,
      })
    }
    if (picked.length >= 5) break
  }
  if (!picked.length) {
    for (const item of byPath.values()) {
      picked.push({ ...item, shortLabel: item.label })
      if (picked.length >= 4) break
    }
  }
  return picked
})

const chordTargets = computed<Record<string, string>>(() => {
  const allowed = new Set([
    ...props.groups.flatMap((group) => group.items.map((item) => item.to)),
    ...props.hubRoutes.map((hub) => hub.to),
    ...props.footerItems.map((item) => item.to),
  ])
  const targets: Record<string, string> = {}
  if (props.homeTo && (props.groups.length > 0 || allowed.has(props.homeTo))) targets.o = props.homeTo
  if (allowed.has('/courses')) targets.c = '/courses'
  else if (allowed.has('/learning')) targets.c = '/learning'
  if (allowed.has('/calendar')) targets.k = '/calendar'
  else if (allowed.has('/timetable')) targets.k = '/timetable'
  if (allowed.has('/jobs')) targets.j = '/jobs'
  if (allowed.has('/chat') || allowed.has('/communication')) targets.m = '/chat'
  if (allowed.has('/finance')) targets.f = '/finance'
  else if (allowed.has('/admin/finance')) targets.f = '/admin/finance'
  else if (allowed.has('/client/finance')) targets.f = '/client/finance'
  if (props.groups.length > 0) targets.n = '/notifications'
  if (allowed.has('/settings')) targets.s = '/settings'
  if (allowed.has('/profile')) targets.p = '/profile'
  return targets
})
let followedLink = false
let awaitingGo = false
let chordTimer: ReturnType<typeof setTimeout> | undefined

function clearChord() {
  awaitingGo = false
  if (chordTimer !== undefined) {
    clearTimeout(chordTimer)
    chordTimer = undefined
  }
}

function toggleShortcuts() {
  shortcutsLoaded.value = true
  shortcutsOpen.value = !shortcutsOpen.value
}

function openShortcutsFromPalette() {
  paletteOpen.value = false
  void nextTick(() => {
    shortcutsLoaded.value = true
    shortcutsOpen.value = true
  })
}

function openPaletteFromDrawer() {
  emit('update:mobileOpen', false)
  void nextTick(() => {
    shortcutsOpen.value = false
    paletteOpen.value = true
  })
}

function toggleSidebar() {
  emit('update:collapsed', !props.collapsed)
}

function isEditableTarget(target: EventTarget | null): boolean {
  const element = target instanceof HTMLElement ? target : null
  if (!element) return false
  if (element.isContentEditable) return true
  return element.tagName === 'INPUT' || element.tagName === 'TEXTAREA' || element.tagName === 'SELECT'
}

/** Used when RouterLink already performs the route transition (avoids duplicate router.push). */
function onFollow(to?: string) {
  clearChord()
  followedLink = !!props.mobileOpen
  const currentPathname = props.currentPath.split(/[?#]/, 1)[0] || '/'
  if (props.mobileOpen && (!to || to === currentPathname)) emit('update:mobileOpen', false)
}

watch(
  () => props.currentPath,
  () => {
    if (props.mobileOpen) {
      followedLink = true
      emit('update:mobileOpen', false)
    }
  },
)

function navigate(to: string) {
  onFollow(to)
  emit('navigate', to)
}

function handleOffline() {
  if (reconnectTimer !== undefined) {
    clearTimeout(reconnectTimer)
    reconnectTimer = undefined
  }
  reconnected.value = false
  isOnline.value = false
}

function handleOnline() {
  const wasOffline = !isOnline.value
  isOnline.value = true
  if (wasOffline) {
    reconnected.value = true
    if (reconnectTimer !== undefined) clearTimeout(reconnectTimer)
    reconnectTimer = setTimeout(() => {
      reconnected.value = false
      reconnectTimer = undefined
    }, 3_500)
  }
}

function onGlobalKeydown(event: KeyboardEvent) {
  if (props.booting || event.isComposing) return
  if (
    !event.altKey &&
    !event.shiftKey &&
    (event.metaKey || event.ctrlKey) &&
    event.key.toLowerCase() === 'k'
  ) {
    const target = event.target as HTMLElement | null
    if (target?.isContentEditable || target?.tagName === 'TEXTAREA') return
    clearChord()
    event.preventDefault()
    paletteOpen.value = !paletteOpen.value
    return
  }
  if (
    !event.altKey &&
    !event.shiftKey &&
    (event.metaKey || event.ctrlKey) &&
    event.key.toLowerCase() === 'b'
  ) {
    if (
      isEditableTarget(event.target) ||
      paletteOpen.value ||
      shortcutsOpen.value ||
      props.mobileOpen ||
      document.querySelector('[role="dialog"]')
    ) {
      return
    }
    clearChord()
    event.preventDefault()
    toggleSidebar()
    return
  }
  if (event.key === 'Escape') {
    clearChord()
    return
  }
  if (
    event.key === '[' &&
    !isEditableTarget(event.target) &&
    !event.metaKey &&
    (!event.ctrlKey || event.altKey)
  ) {
    if (
      paletteOpen.value ||
      shortcutsOpen.value ||
      props.mobileOpen ||
      document.querySelector('[role="dialog"]')
    ) {
      return
    }
    clearChord()
    event.preventDefault()
    toggleSidebar()
    return
  }
  if (isEditableTarget(event.target) || event.ctrlKey || event.metaKey || event.altKey) {
    clearChord()
    return
  }
  if (event.key === '?') {
    if (
      !shortcutsOpen.value &&
      (paletteOpen.value || props.mobileOpen || document.querySelector('[role="dialog"]'))
    ) {
      return
    }
    clearChord()
    event.preventDefault()
    toggleShortcuts()
    return
  }
  if (
    event.shiftKey ||
    paletteOpen.value ||
    shortcutsOpen.value ||
    props.mobileOpen ||
    document.querySelector('[role="dialog"]')
  ) {
    clearChord()
    return
  }
  const key = event.key.toLowerCase()
  if (awaitingGo) {
    const destination = chordTargets.value[key]
    clearChord()
    if (destination) {
      event.preventDefault()
      navigate(destination)
    }
    return
  }
  if (key === 'g' && Object.keys(chordTargets.value).length > 0) {
    awaitingGo = true
    chordTimer = setTimeout(clearChord, 800)
  }
}

let desktop: MediaQueryList | undefined

// The drawer trigger lives outside DialogRoot. Restore keyboard focus on
// dismissal and move to the content when a mobile link was followed.
watch(
  () => props.mobileOpen,
  async (open) => {
    if (open) {
      followedLink = false
      return
    }
    await nextTick()
    if (followedLink || desktop?.matches) main.value?.focus({ preventScroll: true })
    else document.getElementById('mobile-navigation-trigger')?.focus({ preventScroll: true })
  },
)

function closeMobileOnDesktop() {
  if (desktop?.matches && props.mobileOpen) emit('update:mobileOpen', false)
}
onMounted(() => {
  isOnline.value = typeof navigator === 'undefined' ? true : navigator.onLine
  desktop = window.matchMedia('(min-width: 64rem)')
  closeMobileOnDesktop()
  desktop.addEventListener('change', closeMobileOnDesktop)
  window.addEventListener('keydown', onGlobalKeydown)
  window.addEventListener('blur', clearChord)
  window.addEventListener('online', handleOnline)
  window.addEventListener('offline', handleOffline)
})
onBeforeUnmount(() => {
  clearChord()
  if (reconnectTimer !== undefined) clearTimeout(reconnectTimer)
  window.removeEventListener('keydown', onGlobalKeydown)
  window.removeEventListener('blur', clearChord)
  window.removeEventListener('online', handleOnline)
  window.removeEventListener('offline', handleOffline)
})
onUnmounted(() => desktop?.removeEventListener('change', closeMobileOnDesktop))
</script>

<template>
  <div class="flex min-h-dvh overflow-x-clip bg-canvas text-foreground">
    <Button
      v-if="!booting"
      as-child
      class="portal-shell-chrome fixed start-3 top-3 z-50 -translate-y-24 focus-visible:translate-y-0"
    >
      <a href="#main-content" @click.prevent="main?.focus({ preventScroll: true })">{{
        pickText(locale, 'Zum Inhalt springen', 'Skip to content')
      }}</a>
    </Button>
    <aside
      id="desktop-navigation"
      :aria-label="pickText(locale, 'Seitenleiste', 'Sidebar')"
      :class="
        cn(
          'portal-shell-chrome dark sidebar-surface sticky top-0 hidden h-dvh shrink-0 flex-col overflow-hidden border-r border-hairline/60 text-foreground motion-safe:transition-[width] duration-200 lg:flex',
          collapsed ? 'w-20' : 'w-66',
        )
      "
    >
      <div
        :class="
          cn(
            'flex min-h-18 shrink-0 items-center gap-3 px-4 pt-2',
            collapsed && 'flex-col justify-center gap-2 px-0 py-3',
          )
        "
      >
        <slot name="logo">
          <span
            class="grid size-10 shrink-0 place-items-center rounded-xl bg-white p-1 shadow-sm ring-1 ring-white/20"
          >
            <img :src="brandLogo" class="size-full object-contain" alt="" />
          </span>
        </slot>
        <span
          :class="
            collapsed
              ? 'sr-only'
              : 'min-w-0 flex-1 truncate font-display text-xl font-semibold tracking-tight'
          "
          >{{ brand }}</span
        >
        <Button
          v-if="!booting"
          type="button"
          variant="ghost"
          size="icon"
          class="shrink-0 rounded-xl text-muted-foreground"
          :title="
            collapsed
              ? pickText(locale, 'Navigation ausklappen ([ / Strg+B)', 'Expand navigation ([ / Ctrl+B)')
              : pickText(locale, 'Navigation einklappen ([ / Strg+B)', 'Collapse navigation ([ / Ctrl+B)')
          "
          aria-controls="desktop-navigation"
          :aria-expanded="!collapsed"
          aria-keyshortcuts="[ Control+B Meta+B"
          :aria-label="
            collapsed
              ? pickText(locale, 'Navigation ausklappen', 'Expand navigation')
              : pickText(locale, 'Navigation einklappen', 'Collapse navigation')
          "
          @click="toggleSidebar"
        >
          <component :is="collapsed ? PanelLeftOpen : PanelLeftClose" class="size-5" aria-hidden="true" />
        </Button>
      </div>
      <div v-if="booting" class="flex-1 space-y-3 px-3 py-4" aria-hidden="true">
        <div
          v-for="group in 3"
          :key="group"
          class="space-y-2 rounded-2xl border border-hairline/40 bg-surface/25 p-2.5"
        >
          <Skeleton v-if="!collapsed" class="h-3 w-24 bg-white/10" />
          <Skeleton v-for="row in 3" :key="row" :class="cn('h-8 bg-white/10', collapsed && 'w-full')" />
        </div>
      </div>
      <ShellNavigation v-else v-bind="navigation" :collapsed="collapsed" rail @follow="onFollow($event)" />
    </aside>

    <Sheet
      v-if="!booting"
      :open="mobileOpen"
      :title="brand"
      :description="pickText(locale, 'Hauptnavigation', 'Main navigation')"
      side="left"
      @update:open="emit('update:mobileOpen', $event)"
    >
      <template #icon>
        <slot name="logo">
          <img :src="brandLogo" class="size-7 shrink-0 object-contain" alt="" />
        </slot>
      </template>
      <div class="mb-4">
        <Button
          type="button"
          variant="outline"
          shape="pill"
          class="w-full justify-start gap-2.5 text-muted-foreground hover:text-foreground"
          :aria-label="pickText(locale, 'Schnellsuche öffnen', 'Open quick search')"
          @click="openPaletteFromDrawer"
        >
          <Search class="size-4 shrink-0" aria-hidden="true" />
          <span class="truncate">{{ pickText(locale, 'Schnellsuche', 'Quick search') }}</span>
        </Button>
      </div>
      <ShellNavigation v-bind="navigation" @follow="onFollow($event)" @sign-out="emit('signOut')" />
    </Sheet>

    <div class="min-w-0 flex-1">
      <header
        class="portal-shell-chrome sticky top-0 z-30 border-b border-hairline bg-surface/90 px-3 pt-[env(safe-area-inset-top)] shadow-2xs backdrop-blur-md sm:px-5 lg:px-6"
      >
        <div v-if="booting" class="flex min-h-16 items-center justify-between gap-3 py-2" aria-hidden="true">
          <div class="flex min-w-0 items-center gap-3">
            <Skeleton class="size-10 shrink-0 rounded-xl" />
            <Skeleton class="h-5 w-36 rounded-lg" />
          </div>
          <div class="flex shrink-0 items-center gap-2">
            <Skeleton class="hidden h-10 w-56 rounded-full sm:block lg:w-72" />
            <Skeleton class="size-10 rounded-xl" />
            <Skeleton class="size-10 rounded-full" />
          </div>
        </div>
        <div v-else class="flex min-h-16 flex-wrap items-center gap-1.5 py-2 sm:flex-nowrap sm:gap-3">
          <Button
            as-child
            variant="outline"
            size="icon"
            class="shrink-0 rounded-xl bg-transparent text-foreground [&_svg]:size-5"
          >
            <RouterLink
              :to="homeTo"
              :aria-label="pickText(locale, 'Startseite', 'Home')"
              :title="pickText(locale, 'Startseite', 'Home')"
            >
              <House aria-hidden="true" />
            </RouterLink>
          </Button>
          <div class="min-w-0 flex-1">
            <RouterLink
              v-if="parentLink"
              :to="parentLink.to"
              class="inline-flex max-w-full items-center gap-0.5 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-none focus-visible:underline"
            >
              <ChevronLeft class="size-3.5 shrink-0" aria-hidden="true" />
              <span class="truncate">{{ parentLink.label }}</span>
            </RouterLink>
            <h1
              class="truncate font-display text-base font-semibold tracking-tight sm:text-lg"
              :title="title"
            >
              {{ title }}
            </h1>
            <p v-if="subtitle" class="mt-0.5 truncate text-sm text-muted-foreground max-lg:sr-only">
              {{ subtitle }}
            </p>
          </div>
          <HeaderSearch
            v-if="search"
            compact-mobile
            show-palette
            class="shrink-0 sm:w-52 md:w-60 lg:w-72 xl:w-96"
            :placeholder="pickText(locale, 'Im Portal suchen', 'Search portal')"
            :label="pickText(locale, 'Im Portal suchen', 'Search portal')"
            :link-label="pickText(locale, 'Portal durchsuchen', 'Search portal')"
            :clear-label="pickText(locale, 'Suche leeren', 'Clear search')"
            :palette-label="pickText(locale, 'Schnellsuche öffnen', 'Open quick search')"
            :palette-title="pickText(locale, 'Schnellsuche (Strg+K / ⌘K)', 'Quick search (Ctrl+K / ⌘K)')"
            @submit="emit('search', $event)"
            @open-palette="paletteOpen = true"
          />
          <Button
            v-else
            type="button"
            variant="outline"
            size="sm"
            shape="pill"
            class="hidden h-10 shrink-0 gap-2 text-muted-foreground hover:text-foreground sm:inline-flex"
            :aria-label="pickText(locale, 'Schnellsuche öffnen', 'Open quick search')"
            aria-keyshortcuts="Control+K Meta+K"
            :title="pickText(locale, 'Schnellsuche (Strg+K / ⌘K)', 'Quick search (Ctrl+K / ⌘K)')"
            @click="paletteOpen = true"
          >
            <Search class="size-4" aria-hidden="true" />
            <span>{{ pickText(locale, 'Schnellsuche', 'Quick search') }}</span>
            <kbd
              class="hidden rounded border border-hairline bg-surface-muted px-1.5 py-0.5 font-sans text-[0.65rem] font-medium text-muted-foreground md:inline"
            >
              ⌘K
            </kbd>
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            shape="pill"
            class="hidden shrink-0 text-muted-foreground hover:text-foreground lg:inline-flex"
            :aria-label="pickText(locale, 'Tastaturkürzel anzeigen', 'Show keyboard shortcuts')"
            aria-keyshortcuts="?"
            :title="pickText(locale, 'Tastaturkürzel (?)', 'Keyboard shortcuts (?)')"
            @click="toggleShortcuts"
          >
            <Keyboard class="size-4" aria-hidden="true" />
          </Button>
          <div
            v-if="$slots.actions"
            class="order-last flex w-full flex-wrap items-center gap-2 sm:order-none sm:w-auto sm:flex-nowrap"
          >
            <slot name="actions" />
          </div>
          <div v-if="$slots.user" class="flex shrink-0 items-center gap-1.5 sm:gap-2">
            <slot name="user" />
          </div>
          <Button
            id="mobile-navigation-trigger"
            type="button"
            variant="ghost"
            size="icon"
            class="shrink-0 rounded-xl text-foreground lg:hidden"
            :aria-label="pickText(locale, 'Navigation öffnen', 'Open navigation')"
            aria-haspopup="dialog"
            :aria-expanded="mobileOpen"
            @click="emit('update:mobileOpen', true)"
          >
            <Menu class="size-6" aria-hidden="true" />
          </Button>
        </div>
      </header>

      <div
        v-if="!booting && (!isOnline || reconnected || authNotice)"
        class="portal-shell-chrome sticky top-16 z-20 space-y-2 border-b border-hairline bg-canvas/95 px-3 py-2 backdrop-blur-sm sm:px-5 lg:px-6"
      >
        <div
          v-if="!isOnline"
          role="status"
          class="flex items-center gap-2 rounded-xl border border-warning/40 bg-warning/10 px-3 py-2 text-xs font-medium text-foreground"
        >
          <WifiOff class="size-4 shrink-0 text-warning" aria-hidden="true" />
          <span>{{
            pickText(
              locale,
              'Keine Internetverbindung – gespeicherte Inhalte bleiben sichtbar.',
              'No internet connection – cached content remains visible.',
            )
          }}</span>
        </div>
        <div
          v-else-if="reconnected"
          role="status"
          class="flex items-center gap-2 rounded-xl border border-success/40 bg-success/10 px-3 py-2 text-xs font-medium text-foreground"
        >
          <Wifi class="size-4 shrink-0 text-success" aria-hidden="true" />
          <span>{{ pickText(locale, 'Verbindung wiederhergestellt.', 'Connection restored.') }}</span>
        </div>
        <Alert v-if="authNotice" tone="warning" class="py-2 text-xs">
          {{ authNotice }}
        </Alert>
      </div>

      <div
        class="mx-auto flex w-full max-w-[100rem] items-start gap-6 p-4 pb-0 sm:p-6 sm:pb-0 lg:p-8 lg:pb-0"
      >
        <main
          ref="main"
          id="main-content"
          tabindex="-1"
          class="min-w-0 flex-1 scroll-mt-20 pb-[calc(5rem+env(safe-area-inset-bottom))] focus:outline-none lg:pb-8 [&_:focus-visible]:scroll-mt-20"
        >
          <slot />
        </main>
        <slot name="inspector" />
      </div>
    </div>

    <nav
      v-if="!booting && mobileBottomItems.length"
      :aria-label="pickText(locale, 'Schnellnavigation', 'Quick navigation')"
      class="portal-shell-chrome fixed inset-x-0 bottom-0 z-30 border-t border-hairline bg-surface/95 px-1 pb-[env(safe-area-inset-bottom)] backdrop-blur-md lg:hidden"
    >
      <ul class="grid auto-cols-fr grid-flow-col">
        <li v-for="item in mobileBottomItems" :key="item.to" class="min-w-0">
          <RouterLink
            :to="item.to"
            :aria-current="item.active ? 'page' : undefined"
            :class="
              cn(
                'flex min-h-14 min-w-0 flex-col items-center justify-center gap-0.5 rounded-xl px-1 py-1.5 text-[0.6875rem] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                item.active ? 'text-primary' : 'text-muted-foreground hover:text-foreground',
              )
            "
            @click="onFollow(item.to)"
          >
            <component :is="item.icon ?? Circle" class="size-5 shrink-0" aria-hidden="true" />
            <span class="max-w-full truncate">{{ item.shortLabel }}</span>
          </RouterLink>
        </li>
      </ul>
    </nav>

    <div
      v-if="toasts.length"
      aria-live="polite"
      class="portal-shell-chrome pointer-events-none fixed end-4 bottom-20 z-[70] flex w-[min(24rem,calc(100vw-2rem))] flex-col gap-2 lg:bottom-4"
    >
      <Toast
        v-for="toast in toasts"
        :key="toast.id"
        :variant="toast.variant"
        :title="toast.title"
        :message="toast.message"
        dismissible
        class="pointer-events-auto"
        @dismiss="dismissToast(toast.id)"
      />
    </div>

    <CommandPalette
      v-if="!booting && (paletteLoaded || paletteOpen)"
      v-model:open="paletteOpen"
      :groups="groups"
      :hub-routes="hubRoutes"
      :recent-routes="recentRoutes"
      :home-to="homeTo"
      :search-enabled="search"
      :theme="theme"
      :locale="locale"
      :collapsed="collapsed"
      :search-live="searchLive"
      @follow="onFollow"
      @search="emit('search', $event)"
      @update:theme="emit('update:theme', $event)"
      @update:locale="emit('update:locale', $event)"
      @toggle-sidebar="toggleSidebar"
      @show-shortcuts="openShortcutsFromPalette"
    />
    <ShortcutsDialog
      v-if="!booting && shortcutsLoaded"
      v-model:open="shortcutsOpen"
      :chord-targets="chordTargets"
      :locale="locale"
    />
  </div>
</template>
