<script setup lang="ts">
import { House, Layers, Menu, PanelLeftClose, PanelLeftOpen } from 'lucide-vue-next'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import ShellNavigation from '~/components/organisms/ShellNavigation.vue'
import type { NavigationGroupData } from '~/components/molecules/NavigationGroup.vue'
import HeaderSearch from '~/components/molecules/HeaderSearch.vue'
import PanelDrawer from '~/components/molecules/PanelDrawer.vue'
import Button from '~/components/ui/Button.vue'
import { cn } from '~/lib/utils'

type Theme = 'light' | 'dark' | 'system'
const props = withDefaults(
  defineProps<{
    groups: readonly NavigationGroupData[]
    title: string
    subtitle?: string
    build: string | number
    brand?: string
    brandLogo?: string
    collapsed?: boolean
    mobileOpen?: boolean
    theme?: Theme
    /** Target of the header home button. */
    homeTo?: string
    /** Show the global "Im Portal suchen" bar (desktop inline, mobile below the toolbar). */
    search?: boolean
    /** Show an Abmelden action in the navigation footer (especially mobile drawer). */
    showSignOut?: boolean
    signingOut?: boolean
  }>(),
  {
    brand: 'Luminovia',
    collapsed: false,
    mobileOpen: false,
    theme: 'system',
    homeTo: '/',
    search: false,
    showSignOut: false,
    signingOut: false,
  },
)
const emit = defineEmits<{
  'update:collapsed': [value: boolean]
  'update:mobileOpen': [value: boolean]
  'update:theme': [value: Theme]
  navigate: [to: string]
  search: [term: string]
  signOut: []
}>()

const main = ref<HTMLElement>()
const navigation = computed(() => ({
  groups: props.groups,
  build: props.build,
  theme: props.theme,
  showSignOut: props.showSignOut,
  signingOut: props.signingOut,
}))
let followedLink = false

function navigate(to: string) {
  followedLink = !!props.mobileOpen
  if (props.mobileOpen) emit('update:mobileOpen', false)
  emit('navigate', to)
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
  desktop = window.matchMedia('(min-width: 64rem)')
  closeMobileOnDesktop()
  desktop.addEventListener('change', closeMobileOnDesktop)
})
onUnmounted(() => desktop?.removeEventListener('change', closeMobileOnDesktop))
</script>

<template>
  <div class="flex min-h-dvh bg-canvas text-foreground">
    <Button as-child class="fixed start-3 top-3 z-50 -translate-y-24 focus-visible:translate-y-0">
      <a href="#main-content" @click.prevent="main?.focus()">Zum Inhalt springen</a>
    </Button>
    <aside
      id="desktop-navigation"
      :class="
        cn(
          'dark sidebar-surface sticky top-0 hidden h-dvh shrink-0 flex-col overflow-y-auto border-r border-hairline/60 text-foreground motion-safe:transition-[width] duration-200 lg:flex',
          collapsed ? 'w-20' : 'w-66',
        )
      "
    >
      <div
        :class="cn('flex min-h-18 shrink-0 items-center gap-3 px-5 pt-2', collapsed && 'justify-center px-0')"
      >
        <slot name="logo">
          <span
            v-if="brandLogo"
            class="grid size-10 shrink-0 place-items-center rounded-xl bg-white p-1 shadow-sm ring-1 ring-white/20"
          >
            <img :src="brandLogo" class="size-full object-contain" alt="" />
          </span>
          <span
            v-else
            class="grid size-10 shrink-0 place-items-center rounded-xl bg-linear-135 from-brand to-brand-deep text-white shadow-sm"
          >
            <Layers class="size-5" aria-hidden="true" />
          </span>
        </slot>
        <span :class="collapsed ? 'sr-only' : 'truncate font-display text-xl font-semibold tracking-tight'">{{
          brand
        }}</span>
      </div>
      <ShellNavigation
        v-bind="navigation"
        :collapsed="collapsed"
        rail
        @navigate="navigate"
        @update:theme="emit('update:theme', $event)"
      />
    </aside>

    <PanelDrawer
      :open="mobileOpen"
      :title="brand"
      description="Hauptnavigation"
      side="left"
      @update:open="emit('update:mobileOpen', $event)"
    >
      <template #icon>
        <slot name="logo"
          ><img v-if="brandLogo" :src="brandLogo" class="size-7 shrink-0 object-contain" alt="" /><Layers
            v-else
            class="size-5 text-primary"
            aria-hidden="true"
        /></slot>
      </template>
      <ShellNavigation
        v-bind="navigation"
        @navigate="navigate"
        @update:theme="emit('update:theme', $event)"
        @sign-out="emit('signOut')"
      />
    </PanelDrawer>

    <div class="min-w-0 flex-1">
      <header
        class="sticky top-0 z-30 border-b border-hairline bg-surface/90 px-3 pt-[env(safe-area-inset-top)] shadow-2xs backdrop-blur-md sm:px-5 lg:px-6"
      >
        <div class="flex min-h-16 flex-wrap items-center gap-2 py-2 sm:gap-3">
          <Button
            as-child
            variant="outline"
            size="icon"
            class="shrink-0 rounded-xl bg-transparent text-foreground [&_svg]:size-5"
          >
            <RouterLink :to="homeTo" aria-label="Startseite" title="Startseite">
              <House aria-hidden="true" />
            </RouterLink>
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            class="hidden shrink-0 rounded-xl text-muted-foreground lg:inline-flex"
            :title="collapsed ? 'Navigation ausklappen' : 'Navigation einklappen'"
            aria-controls="desktop-navigation"
            :aria-expanded="!collapsed"
            :aria-label="collapsed ? 'Navigation ausklappen' : 'Navigation einklappen'"
            @click="emit('update:collapsed', !collapsed)"
          >
            <component :is="collapsed ? PanelLeftOpen : PanelLeftClose" class="size-5" aria-hidden="true" />
          </Button>
          <div class="min-w-0 flex-1 lg:max-w-xs lg:flex-none xl:max-w-sm">
            <h1
              class="truncate font-display text-base font-semibold tracking-tight max-lg:sr-only sm:text-lg"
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
            class="mx-auto hidden w-full max-w-xl flex-1 lg:flex"
            @submit="emit('search', $event)"
          />
          <div v-else class="hidden flex-1 lg:block" />
          <div
            v-if="$slots.actions"
            class="order-last flex w-full flex-wrap items-center gap-2 sm:order-none sm:w-auto"
          >
            <slot name="actions" />
          </div>
          <div v-if="$slots.user" class="flex shrink-0 items-center gap-1.5 sm:gap-2">
            <slot name="user" />
          </div>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            class="shrink-0 rounded-xl text-foreground lg:hidden"
            id="mobile-navigation-trigger"
            aria-label="Navigation öffnen"
            aria-haspopup="dialog"
            :aria-expanded="mobileOpen"
            @click="emit('update:mobileOpen', true)"
          >
            <Menu class="size-6" aria-hidden="true" />
          </Button>
        </div>
        <HeaderSearch v-if="search" class="mb-3 lg:hidden" @submit="emit('search', $event)" />
      </header>
      <div class="mx-auto flex w-full max-w-[100rem] items-start gap-6 p-4 sm:p-6 lg:p-8">
        <main
          ref="main"
          id="main-content"
          tabindex="-1"
          class="min-w-0 flex-1 scroll-mt-20 focus:outline-none [&_:focus-visible]:scroll-mt-20"
        >
          <slot />
        </main>
        <slot name="inspector" />
      </div>
    </div>
  </div>
</template>
