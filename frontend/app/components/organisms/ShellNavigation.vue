<script setup lang="ts">
import { computed } from 'vue'
import ThemePicker from '~/components/atoms/ThemePicker.vue'
import NavigationGroup, { type NavigationGroupData } from '~/components/molecules/NavigationGroup.vue'
import { cn } from '~/lib/utils'

const props = defineProps<{
  groups: readonly NavigationGroupData[]
  collapsed?: boolean
  build: string | number
  theme: 'light' | 'dark' | 'system'
}>()
const emit = defineEmits<{
  'update:theme': [value: 'light' | 'dark' | 'system']
  navigate: [to: string]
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
        v-for="group in visible"
        :key="group.label"
        :group="group"
        :collapsed="collapsed"
        @navigate="emit('navigate', $event)"
      />
    </nav>
    <footer
      :class="
        cn(
          'mt-5 border-t border-hairline pt-4 lg:mt-0 lg:p-3',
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
        :class="collapsed ? 'sr-only' : 'mt-2 truncate text-center font-mono text-xs text-muted-foreground'"
      >
        Build {{ build }}
      </p>
    </footer>
  </div>
</template>
