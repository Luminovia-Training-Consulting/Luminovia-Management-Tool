<script setup lang="ts">
import { Layers, Menu, PanelLeftClose, PanelLeftOpen } from 'lucide-vue-next'
import { onMounted, onUnmounted } from 'vue'
import ThemePicker from '~/components/atoms/ThemePicker.vue'
import NavigationGroup, { type NavigationGroupData } from '~/components/molecules/NavigationGroup.vue'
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

function navigate(to: string) {
  if (props.mobileOpen) emit('update:mobileOpen', false)
  emit('navigate', to)
}

let desktop: MediaQueryList | undefined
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
    <aside
      :class="
        cn(
          'sticky top-0 hidden h-dvh shrink-0 flex-col border-r border-hairline bg-surface lg:flex',
          collapsed ? 'w-20' : 'w-68',
        )
      "
    >
      <div :class="cn('flex min-h-20 items-center gap-3 px-5', collapsed && 'justify-center px-0')">
        <slot name="logo">
          <span class="grid size-9 shrink-0 place-items-center rounded-xl bg-primary text-primary-foreground">
            <Layers class="size-5" aria-hidden="true" />
          </span>
        </slot>
        <span :class="collapsed ? 'sr-only' : 'truncate text-lg font-semibold tracking-tight'">{{
          brand
        }}</span>
      </div>
      <nav
        id="desktop-navigation"
        aria-label="Hauptnavigation"
        :class="cn('min-h-0 flex-1 space-y-7 overflow-y-auto px-4 py-4', collapsed && 'space-y-5')"
      >
        <NavigationGroup
          v-for="group in groups"
          :key="group.label"
          :group="group"
          :collapsed="collapsed"
          @navigate="navigate"
        />
      </nav>
      <footer
        :class="cn('space-y-3 border-t border-hairline p-4', collapsed && 'grid justify-items-center px-1')"
      >
        <ThemePicker
          :model-value="theme"
          :compact="collapsed"
          @update:model-value="emit('update:theme', $event)"
        />
        <p
          :title="`Build ${build}`"
          class="max-w-full truncate text-center font-mono text-xs text-muted-foreground"
        >
          <span :class="collapsed && 'sr-only'">Build </span>{{ build }}
        </p>
      </footer>
    </aside>

    <PanelDrawer
      :open="mobileOpen"
      :title="brand"
      description="Hauptnavigation"
      side="left"
      @update:open="emit('update:mobileOpen', $event)"
    >
      <template #icon>
        <slot name="logo"><Layers class="size-5 text-primary" aria-hidden="true" /></slot>
      </template>
      <nav aria-label="Hauptnavigation" class="space-y-7">
        <NavigationGroup v-for="group in groups" :key="group.label" :group="group" @navigate="navigate" />
      </nav>
      <template #footer>
        <ThemePicker :model-value="theme" @update:model-value="emit('update:theme', $event)" />
        <p class="mt-3 text-center font-mono text-xs text-muted-foreground">Build {{ build }}</p>
      </template>
    </PanelDrawer>

    <div class="min-w-0 flex-1">
      <header
        class="flex min-h-20 flex-wrap items-center gap-x-3 gap-y-2 border-b border-hairline bg-surface px-4 py-3 sm:px-6 lg:px-8"
      >
        <Button
          type="button"
          variant="ghost"
          size="icon"
          class="size-11 shrink-0 lg:hidden"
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
          class="hidden shrink-0 lg:inline-flex"
          aria-controls="desktop-navigation"
          :aria-expanded="!collapsed"
          :aria-label="collapsed ? 'Navigation ausklappen' : 'Navigation einklappen'"
          @click="emit('update:collapsed', !collapsed)"
        >
          <component :is="collapsed ? PanelLeftOpen : PanelLeftClose" class="size-5" aria-hidden="true" />
        </Button>
        <div class="min-w-0 flex-1">
          <h1 class="text-lg font-semibold tracking-tight wrap-anywhere sm:text-xl">{{ title }}</h1>
          <p v-if="subtitle" class="mt-0.5 text-sm text-muted-foreground">{{ subtitle }}</p>
        </div>
        <div
          v-if="$slots.actions"
          class="order-last flex w-full flex-wrap items-center gap-2 sm:order-none sm:w-auto"
        >
          <slot name="actions" />
        </div>
        <slot name="user" />
      </header>
      <div class="flex items-start gap-6 p-4 sm:p-6 lg:p-8">
        <main id="main-content" tabindex="-1" class="min-w-0 flex-1 focus:outline-none"><slot /></main>
        <slot name="inspector" />
      </div>
    </div>
  </div>
</template>
