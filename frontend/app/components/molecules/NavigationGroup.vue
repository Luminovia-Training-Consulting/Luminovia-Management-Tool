<script lang="ts">
import type { Tone } from '~/lib/tones'

export interface NavigationItem {
  label: string
  to: string
  icon?: string
  badge?: string | number
  active?: boolean
}

export interface NavigationGroupData {
  id?: string
  label: string
  tone?: Tone
  items: readonly NavigationItem[]
}
</script>

<script setup lang="ts">
import { computed } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { toneClass } from '~/lib/tones'
import { cn } from '~/lib/utils'

const props = withDefaults(
  defineProps<{
    group: NavigationGroupData
    collapsed?: boolean
    tone?: Tone
    grid?: boolean
    open?: boolean
  }>(),
  { tone: 'blue', grid: false, open: true },
)
const emit = defineEmits<{
  follow: [to: string]
  'update:open': [value: boolean]
}>()

const resolvedTone = computed(() => props.group.tone ?? props.tone)
const hasActive = computed(() => props.group.items.some((item) => item.active))

function follow(event: MouseEvent, to: string) {
  if (!event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey && event.button === 0)
    emit('follow', to)
}

function onToggle(next: boolean) {
  if (hasActive.value) return
  emit('update:open', next)
}
</script>

<template>
  <section
    v-if="collapsed"
    :aria-label="group.label"
    :class="cn(toneClass[resolvedTone], 'not-first:border-t not-first:border-hairline/50 not-first:pt-2.5')"
  >
    <h2 class="sr-only">{{ group.label }}</h2>
    <ul class="space-y-1">
      <li v-for="item in group.items" :key="item.to">
        <UButton
          :to="item.to"
          color="neutral"
          variant="ghost"
          :aria-current="item.active ? 'page' : undefined"
          :title="item.label"
          :class="
            cn(
              'relative min-h-11 w-full justify-center rounded-xl px-0 text-sm font-medium text-foreground/80 hover:bg-tone/12 hover:text-foreground lg:min-h-10',
              item.active &&
                'btn-brand-gradient font-semibold text-white shadow-md shadow-brand/25 hover:bg-transparent hover:text-white hover:brightness-110',
            )
          "
          @click="follow($event, item.to)"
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
            <UIcon :name="item.icon ?? 'i-lucide-circle'" class="size-4.5 shrink-0" />
          </span>
          <span class="sr-only">{{ item.label }}</span>
          <UBadge v-if="item.badge !== undefined" class="sr-only">{{ item.badge }}</UBadge>
        </UButton>
      </li>
    </ul>
  </section>

  <section
    v-else-if="hasActive"
    :aria-label="group.label"
    :class="cn(toneClass[resolvedTone], 'rounded-2xl border border-tone/45 bg-tone/8')"
  >
    <h2 class="flex min-h-10 items-center gap-2 px-3 py-2">
      <span aria-hidden="true" class="size-2 shrink-0 rounded-full bg-tone" />
      <span class="truncate font-sans text-[0.6875rem] font-semibold tracking-[0.12em] text-tone uppercase">
        {{ group.label }}
      </span>
    </h2>
    <div class="border-t border-tone/25 p-1.5">
      <ul :class="props.grid ? 'grid grid-cols-1 gap-1 sm:grid-cols-2' : 'space-y-0.5'">
        <li v-for="item in group.items" :key="item.to">
          <UButton
            :to="item.to"
            color="neutral"
            variant="ghost"
            :aria-current="item.active ? 'page' : undefined"
            :class="
              cn(
                'relative min-h-11 w-full justify-start gap-2.5 rounded-xl px-2.5 text-sm font-medium text-foreground/85 hover:bg-tone/12 hover:text-foreground lg:min-h-10',
                props.grid && 'gap-2 px-2 py-2 text-xs sm:text-sm',
                item.active &&
                  'btn-brand-gradient font-semibold text-white shadow-md shadow-brand/25 hover:bg-transparent hover:text-white hover:brightness-110',
              )
            "
            @click="follow($event, item.to)"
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
            <span class="min-w-0 truncate text-start" :title="item.label">{{ item.label }}</span>
            <UBadge
              v-if="item.badge !== undefined"
              color="neutral"
              variant="soft"
              :class="
                cn(
                  'ml-auto tabular-nums',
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
    </div>
  </section>

  <PortalDisclosure
    v-else
    :open="props.open"
    :class="
      cn(
        toneClass[resolvedTone],
        'rounded-2xl border border-hairline/65 bg-surface/45 shadow-none hover:border-tone/40',
      )
    "
    trigger-class="min-h-11 gap-2 rounded-2xl px-3 py-2 text-start hover:bg-tone/10 lg:min-h-10"
    content-class="border-t border-hairline/45 p-1.5"
    @update:open="onToggle"
  >
    <template #summary>
      <span class="flex min-w-0 items-center gap-2">
        <span aria-hidden="true" class="size-2 shrink-0 rounded-full bg-tone" />
        <span
          class="truncate font-sans text-[0.6875rem] font-semibold tracking-[0.12em] text-foreground/85 uppercase"
        >
          {{ group.label }}
        </span>
        <UBadge
          v-if="!props.open"
          color="neutral"
          variant="soft"
          size="xs"
          class="ms-auto bg-tone/15 px-1.5 py-0.5 text-[0.625rem] leading-none font-semibold text-tone tabular-nums"
        >
          {{ group.items.length }}
        </UBadge>
      </span>
    </template>
    <ul :class="props.grid ? 'grid grid-cols-1 gap-1 sm:grid-cols-2' : 'space-y-0.5'">
      <li v-for="item in group.items" :key="item.to">
        <UButton
          :to="item.to"
          color="neutral"
          variant="ghost"
          :class="
            cn(
              'relative min-h-11 w-full justify-start gap-2.5 rounded-xl px-2.5 text-sm font-medium text-foreground/80 hover:bg-tone/12 hover:text-foreground lg:min-h-10',
              props.grid && 'gap-2 px-2 py-2 text-xs sm:text-sm',
            )
          "
          @click="follow($event, item.to)"
        >
          <span
            aria-hidden="true"
            class="grid size-7 shrink-0 place-items-center rounded-lg bg-tone/15 text-tone transition-colors duration-150"
          >
            <UIcon :name="item.icon ?? 'i-lucide-circle'" class="size-4 shrink-0" />
          </span>
          <span class="min-w-0 truncate text-start" :title="item.label">{{ item.label }}</span>
          <UBadge
            v-if="item.badge !== undefined"
            color="neutral"
            variant="soft"
            class="ml-auto bg-tone/15 text-tone ring-1 ring-inset ring-tone/30 tabular-nums"
          >
            {{ item.badge }}
          </UBadge>
        </UButton>
      </li>
    </ul>
  </PortalDisclosure>
</template>
