import { computed, nextTick, onBeforeUnmount, onMounted, onUnmounted, ref, watch, type Ref } from 'vue'
import type { NavigationGroupData, NavigationItem } from '~/components/molecules/NavigationGroup.vue'
import { pickText, type AppLocale } from '~/lib/i18n'
import type { HubRouteEntry } from '~/lib/navigation'

export type MobileBottomItem = NavigationItem & { shortLabel: string }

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

function isEditableTarget(target: EventTarget | null): boolean {
  const element = target instanceof HTMLElement ? target : null
  if (!element) return false
  if (element.isContentEditable) return true
  return element.tagName === 'INPUT' || element.tagName === 'TEXTAREA' || element.tagName === 'SELECT'
}

function hasOpenOverlay(): boolean {
  if (typeof document === 'undefined') return false
  return Boolean(
    document.querySelector('[role="dialog"], [role="alertdialog"], dialog[open], [aria-modal="true"]'),
  )
}

export function useAppShell(
  props: {
    groups: readonly NavigationGroupData[]
    footerItems: readonly NavigationItem[]
    hubRoutes: readonly HubRouteEntry[]
    collapsed: boolean
    mobileOpen: boolean
    locale: AppLocale
    homeTo: string
    currentPath: string
  },
  main: Ref<HTMLElement | undefined>,
  callbacks: {
    setCollapsed: (value: boolean) => void
    setMobileOpen: (value: boolean) => void
    navigate: (to: string) => void
  },
) {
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

  const mobileBottomItems = computed<readonly MobileBottomItem[]>(() => {
    const byPath = new Map<string, NavigationItem>()
    for (const group of props.groups) {
      for (const item of group.items) byPath.set(item.to, item)
    }
    const picked: MobileBottomItem[] = []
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
    callbacks.setMobileOpen(false)
    void nextTick(() => {
      shortcutsOpen.value = false
      paletteOpen.value = true
    })
  }

  function toggleSidebar() {
    callbacks.setCollapsed(!props.collapsed)
  }

  /** Used when RouterLink already performs the route transition (avoids duplicate router.push). */
  function onFollow(to?: string) {
    clearChord()
    followedLink = !!props.mobileOpen
    const currentPathname = props.currentPath.split(/[?#]/, 1)[0] || '/'
    if (props.mobileOpen && (!to || to === currentPathname)) callbacks.setMobileOpen(false)
  }

  watch(
    () => props.currentPath,
    () => {
      if (props.mobileOpen) {
        followedLink = true
        callbacks.setMobileOpen(false)
      }
    },
  )

  function navigate(to: string) {
    onFollow(to)
    callbacks.navigate(to)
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
    if (event.isComposing) return
    if (
      !event.altKey &&
      !event.shiftKey &&
      (event.metaKey || event.ctrlKey) &&
      event.key.toLowerCase() === 'k'
    ) {
      const target = event.target as HTMLElement | null
      if (
        target?.isContentEditable ||
        target?.tagName === 'TEXTAREA' ||
        props.mobileOpen ||
        shortcutsOpen.value ||
        (!paletteOpen.value && hasOpenOverlay())
      ) {
        return
      }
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
        hasOpenOverlay()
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
      if (paletteOpen.value || shortcutsOpen.value || props.mobileOpen || hasOpenOverlay()) {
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
      if (!shortcutsOpen.value && (paletteOpen.value || props.mobileOpen || hasOpenOverlay())) {
        return
      }
      clearChord()
      event.preventDefault()
      toggleShortcuts()
      return
    }
    if (event.shiftKey || paletteOpen.value || shortcutsOpen.value || props.mobileOpen || hasOpenOverlay()) {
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
    if (desktop?.matches && props.mobileOpen) callbacks.setMobileOpen(false)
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

  return {
    paletteOpen,
    paletteLoaded,
    shortcutsOpen,
    shortcutsLoaded,
    isOnline,
    reconnected,
    mobileBottomItems,
    chordTargets,
    toggleShortcuts,
    openShortcutsFromPalette,
    openPaletteFromDrawer,
    toggleSidebar,
    onFollow,
  }
}
