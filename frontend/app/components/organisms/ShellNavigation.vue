<script setup lang="ts">
import { LogOut } from 'lucide-vue-next'
import { computed } from 'vue'
import ThemePicker from '~/components/atoms/ThemePicker.vue'
import NavigationGroup, { type NavigationGroupData } from '~/components/molecules/NavigationGroup.vue'
import Button from '~/components/ui/Button.vue'
import { toneAt } from '~/lib/tones'
import { cn } from '~/lib/utils'

const props = defineProps<{
  groups: readonly NavigationGroupData[]
  collapsed?: boolean
  build: string | number
  theme: 'light' | 'dark' | 'system'
  /** Rendered on the navy desktop rail: leaves room for the decorative colour drops. */
  rail?: boolean
  showSignOut?: boolean
  signingOut?: boolean
}>()
const emit = defineEmits<{
  'update:theme': [value: 'light' | 'dark' | 'system']
  navigate: [to: string]
  signOut: []
}>()
const visible = computed(() => props.groups.filter((group) => group.items.length))
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col">
    <nav
      aria-label="Hauptnavigation"
      :class="
        cn(
          'flex-1 space-y-5 lg:min-h-0 lg:overflow-y-auto lg:overscroll-contain lg:px-3 lg:py-4',
          collapsed && 'space-y-3',
        )
      "
    >
      <NavigationGroup
        v-for="(group, index) in visible"
        :key="group.label"
        :group="group"
        :tone="toneAt(index)"
        :collapsed="collapsed"
        :grid="!rail"
        @navigate="emit('navigate', $event)"
      />
    </nav>
    <footer
      :class="
        cn(
          'mt-5 border-t border-hairline/70 pt-4 lg:mt-0 lg:p-3',
          rail && 'lg:pb-16',
          collapsed && 'lg:grid lg:justify-items-center lg:px-1',
        )
      "
    >
      <ThemePicker
        :model-value="theme"
        :compact="collapsed"
        @update:model-value="emit('update:theme', $event)"
      />
      <p
        :title="'Build ' + build"
        :class="
          collapsed ? 'sr-only' : 'mt-2 truncate text-center font-mono text-xs text-muted-foreground/90'
        "
      >
        Build {{ build }}
      </p>
      <Button
        v-if="showSignOut && !rail"
        variant="ghost"
        :disabled="signingOut"
        class="mt-2 min-h-11 w-full justify-start gap-2.5 rounded-xl px-3 text-danger hover:bg-danger/10 hover:text-danger"
        @click="emit('signOut')"
      >
        <LogOut aria-hidden="true" />
        Abmelden
      </Button>
    </footer>
  </div>
</template>
