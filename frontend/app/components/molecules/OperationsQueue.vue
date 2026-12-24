<script setup lang="ts">
import { ref, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import { portalCardClass, type Tone } from '~/lib/tones'

const props = withDefaults(
  defineProps<{
    title: string
    items: { title: string; detail: string; to: string }[]
    accent?: Tone
    collapsible?: boolean
  }>(),
  { accent: 'blue', collapsible: false },
)
const open = defineModel<boolean>('open', { default: true })
const count = ref(8)
watch(
  () => props.items,
  () => {
    count.value = 8
  },
)
</script>
<template>
  <UCard
    :class="[portalCardClass({ accent }), 'min-w-0 self-start rounded-2xl text-sm']"
    :ui="{ body: 'space-y-3 p-4' }"
  >
    <div class="flex items-center justify-between gap-2">
      <h2 class="min-w-0 font-display font-semibold wrap-anywhere">{{ title }}</h2>
      <div class="flex shrink-0 items-center gap-1.5">
        <UBadge color="primary" variant="soft" class="tabular-nums">{{ items.length }}</UBadge>
        <UButton
          v-if="collapsible"
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          square
          class="size-9 min-h-0 rounded-full p-0"
          :aria-expanded="open"
          :aria-label="open ? `${title} einklappen` : `${title} ausklappen`"
          @click="open = !open"
        >
          <UIcon
            name="i-lucide-chevron-down"
            class="size-4 text-muted-foreground transition-transform duration-200"
            :class="{ 'rotate-180': open }"
            aria-hidden="true"
          />
        </UButton>
      </div>
    </div>
    <template v-if="!collapsible || open">
      <slot />
      <ul v-if="items.length" class="divide-y divide-hairline/80">
        <li v-for="(item, index) in items.slice(0, count)" :key="index" class="grid gap-1 py-2 wrap-anywhere">
          <NuxtLink v-if="item.to" :to="item.to" class="underline">{{ item.title }}</NuxtLink
          ><span v-else>{{ item.title }}</span>
          <span v-if="item.detail" class="text-muted-foreground">{{ item.detail }}</span>
        </li>
      </ul>
      <p v-else class="text-muted-foreground">Keine Einträge.</p>
      <template v-if="count < items.length">
        <p class="text-xs text-muted-foreground tabular-nums">
          {{ Math.min(count, items.length) }} von {{ items.length }} angezeigt
        </p>
        <InfiniteSentinel :key="count" @visible="count += 8" />
      </template>
    </template>
  </UCard>
</template>
