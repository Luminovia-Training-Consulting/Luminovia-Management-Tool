<script lang="ts">
const GROUPS_STORAGE_KEY = 'luminovia.sidebar-groups'
let savedRailScrollTop = 0
</script>

<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import NavigationGroup, {
  type NavigationGroupData,
  type NavigationItem,
} from '~/components/molecules/NavigationGroup.vue'
import { pickText, type AppLocale } from '~/lib/i18n'
import { readStorageJson, writeStorageJson } from '~/lib/storage'
import { toneAt } from '~/lib/tones'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{
    groups: readonly NavigationGroupData[]
    footerItems?: readonly NavigationItem[]
    collapsed?: boolean
    build: string | number
    locale?: AppLocale
    /** Rendered on the navy desktop rail: leaves room for the decorative colour drops. */
    rail?: boolean
    showSignOut?: boolean
    signingOut?: boolean
  }>(),
  { footerItems: () => [], locale: 'de' },
)
const emit = defineEmits<{
  follow: [to: string]
  signOut: []
}>()
const navRef = ref<HTMLElement>()
const groupOpen = ref<Record<string, boolean>>({})
const visible = computed(() => props.groups.filter((group) => group.items.length))
const activeTo = computed(
  () => visible.value.flatMap((group) => group.items).find((item) => item.active)?.to ?? '',
)

function groupKey(group: NavigationGroupData) {
  return group.id ?? group.label
}

function readStoredGroups(): Record<string, boolean> {
  const parsed = readStorageJson<unknown>(GROUPS_STORAGE_KEY)
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {}
  const next: Record<string, boolean> = {}
  for (const [key, value] of Object.entries(parsed)) {
    if (typeof value === 'boolean') next[key] = value
  }
  return next
}

function isGroupOpen(group: NavigationGroupData) {
  return groupOpen.value[groupKey(group)] ?? true
}

function setGroupOpen(group: NavigationGroupData, open: boolean) {
  const key = groupKey(group)
  const next = { ...groupOpen.value, [key]: open }
  groupOpen.value = next
  writeStorageJson(GROUPS_STORAGE_KEY, next)
}

function onNavScroll() {
  if (!props.rail || !navRef.value) return
  savedRailScrollTop = navRef.value.scrollTop
}

function onFollow(to: string) {
  if (props.rail && navRef.value) {
    savedRailScrollTop = navRef.value.scrollTop
  }
  emit('follow', to)
}

function onFooterFollow(event: MouseEvent, to: string) {
  if (!event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey && event.button === 0) onFollow(to)
}

async function preserveOrRevealActive(initial: boolean) {
  await nextTick()
  const nav = navRef.value
  if (!nav) return
  if (props.rail && savedRailScrollTop > 0) {
    nav.scrollTop = savedRailScrollTop
    return
  }
  if (!initial || !activeTo.value) return
  const activeEl = nav.querySelector<HTMLElement>('[aria-current="page"]')
  if (!activeEl) return
  const containerRect = nav.getBoundingClientRect()
  const itemRect = activeEl.getBoundingClientRect()
  if (itemRect.top < containerRect.top || itemRect.bottom > containerRect.bottom) {
    activeEl.scrollIntoView({ block: 'nearest' })
    if (props.rail) savedRailScrollTop = nav.scrollTop
  }
}

watch(activeTo, () => {
  void preserveOrRevealActive(false)
})

onMounted(() => {
  groupOpen.value = readStoredGroups()
  void preserveOrRevealActive(true)
})
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col">
    <nav
      ref="navRef"
      :aria-label="pickText(locale, 'Hauptnavigation', 'Main navigation')"
      :class="
        cn(
          'flex-1 space-y-2.5 lg:min-h-0 lg:overflow-y-auto lg:overscroll-contain lg:px-3 lg:py-3',
          collapsed && 'space-y-3',
        )
      "
      @scroll.passive="onNavScroll"
    >
      <NavigationGroup
        v-for="(group, index) in visible"
        :key="groupKey(group)"
        :group="group"
        :tone="group.tone ?? toneAt(index)"
        :open="isGroupOpen(group)"
        :collapsed="collapsed"
        :grid="!rail"
        @update:open="setGroupOpen(group, $event)"
        @follow="onFollow($event)"
      />
    </nav>
    <component
      :is="rail ? 'footer' : 'div'"
      :class="
        cn(
          'mt-4 border-t border-hairline/70 pt-3 lg:mt-0 lg:p-3',
          rail && 'lg:pb-16',
          collapsed && 'lg:grid lg:justify-items-center lg:px-1.5',
        )
      "
    >
      <ul v-if="footerItems.length" :class="cn('mb-2.5 space-y-1', collapsed && 'w-full')">
        <li v-for="item in footerItems" :key="item.to" class="tone-sky">
          <UButton
            :to="item.to"
            color="neutral"
            variant="ghost"
            :aria-current="item.active ? 'page' : undefined"
            :title="collapsed ? item.label : undefined"
            :class="
              cn(
                'relative min-h-10 w-full justify-start gap-2.5 rounded-xl px-2.5 text-sm font-medium text-default/85 hover:bg-tone/12 hover:text-default',
                item.active &&
                  'btn-brand-gradient font-semibold text-white shadow-md shadow-brand/25 hover:bg-transparent hover:text-white hover:brightness-110',
                collapsed && 'justify-center px-0',
              )
            "
            @click="onFooterFollow($event, item.to)"
          >
            <span
              aria-hidden="true"
              :class="
                cn(
                  'grid size-7 shrink-0 place-items-center rounded-lg bg-tone/15 text-tone transition-colors duration-150',
                  item.active && 'bg-white/20 text-white',
                )
              "
            >
              <UIcon :name="item.icon ?? 'i-lucide-circle'" class="size-4 shrink-0" />
            </span>
            <span
              :title="collapsed ? undefined : item.label"
              :class="collapsed ? 'sr-only' : 'min-w-0 truncate text-start'"
              >{{ item.label }}</span
            >
            <UBadge
              v-if="item.badge !== undefined"
              color="neutral"
              variant="soft"
              :class="
                cn(
                  collapsed ? 'sr-only' : 'ml-auto tabular-nums',
                  item.active
                    ? 'bg-white/20 text-white ring-1 ring-inset ring-white/25'
                    : 'bg-tone/15 text-tone ring-1 ring-inset ring-tone/30',
                )
              "
            >
              {{ item.badge }}
            </UBadge>
          </UButton>
        </li>
      </ul>
      <p
        :title="'Build ' + build"
        :class="collapsed ? 'sr-only' : 'truncate text-center font-mono text-xs text-muted/90'"
      >
        Build {{ build }}
      </p>
      <UButton
        v-if="showSignOut && !rail"
        type="button"
        color="error"
        variant="ghost"
        icon="i-lucide-log-out"
        :disabled="signingOut"
        class="mt-2 min-h-11 w-full justify-start gap-2.5 rounded-xl px-3 text-danger hover:bg-danger/10 hover:text-danger"
        @click="emit('signOut')"
      >
        {{ pickText(locale, 'Abmelden', 'Sign out') }}
      </UButton>
    </component>
  </div>
</template>
