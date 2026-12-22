<script setup lang="ts">
import { Layers, Menu, PanelLeftClose, PanelLeftOpen } from 'lucide-vue-next'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import ShellNavigation from '~/components/organisms/ShellNavigation.vue'
import type { NavigationGroupData } from '~/components/molecules/NavigationGroup.vue'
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
  }>(),
  { brand: 'Luminovia', collapsed: false, mobileOpen: false, theme: 'system' },
)
const emit = defineEmits<{
  'update:collapsed': [value: boolean]
  'update:mobileOpen': [value: boolean]
  'update:theme': [value: Theme]
  navigate: [to: string]
}>()

const main = ref<HTMLElement>()
const navigation = computed(() => ({ groups: props.groups, build: props.build, theme: props.theme }))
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
          'sticky top-0 hidden h-dvh shrink-0 flex-col overflow-y-auto border-r border-hairline bg-surface motion-safe:transition-[width] duration-200 lg:flex',
          collapsed ? 'w-18' : 'w-64',
        )
      "
    >
      <div
        :class="
          cn(
            'flex min-h-16 shrink-0 items-center gap-3 border-b border-hairline px-5',
            collapsed && 'justify-center px-0',
          )
        "
      >
        <slot name="logo">
          <img v-if="brandLogo" :src="brandLogo" class="size-9 shrink-0 object-contain" alt="" />
          <span
            v-else
            class="grid size-9 shrink-0 place-items-center rounded-xl bg-primary text-primary-foreground shadow-xs"
          >
            <Layers class="size-5" aria-hidden="true" />
          </span>
        </slot>
        <span :class="collapsed ? 'sr-only' : 'truncate text-lg font-semibold tracking-tight'">{{
          brand
        }}</span>
      </div>
      <ShellNavigation
        v-bind="navigation"
        :collapsed="collapsed"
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
      />
    </PanelDrawer>

    <div class="min-w-0 flex-1">
      <header
        class="sticky top-0 z-30 flex min-h-16 flex-wrap items-center gap-2 border-b border-hairline bg-surface/90 px-2 py-2 shadow-2xs backdrop-blur-md sm:px-5 lg:px-6"
      >
        <Button
          type="button"
          variant="ghost"
          size="icon"
          class="size-11 shrink-0 text-muted-foreground lg:hidden"
          id="mobile-navigation-trigger"
          aria-label="Navigation öffnen"
          aria-haspopup="dialog"
          :aria-expanded="mobileOpen"
          @click="emit('update:mobileOpen', true)"
        >
          <Menu class="size-5" aria-hidden="true" />
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          class="hidden shrink-0 text-muted-foreground lg:inline-flex"
          :title="collapsed ? 'Navigation ausklappen' : 'Navigation einklappen'"
          aria-controls="desktop-navigation"
          :aria-expanded="!collapsed"
          :aria-label="collapsed ? 'Navigation ausklappen' : 'Navigation einklappen'"
          @click="emit('update:collapsed', !collapsed)"
        >
          <component :is="collapsed ? PanelLeftOpen : PanelLeftClose" class="size-5" aria-hidden="true" />
        </Button>
        <div class="min-w-0 flex-1">
          <h1 class="text-base font-semibold tracking-tight wrap-anywhere sm:text-lg">{{ title }}</h1>
          <p v-if="subtitle" class="mt-0.5 text-sm text-muted-foreground">{{ subtitle }}</p>
        </div>
        <div
          v-if="$slots.actions"
          class="order-last flex w-full flex-wrap items-center gap-2 sm:order-none sm:w-auto"
        >
          <slot name="actions" />
        </div>
        <div v-if="$slots.user" class="flex shrink-0 items-center gap-2">
          <slot name="user" />
        </div>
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
