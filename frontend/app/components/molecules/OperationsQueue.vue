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
    <UCollapsible v-if="collapsible" v-model:open="open" class="space-y-3">
      <UButton
        type="button"
        color="neutral"
        variant="ghost"
        class="h-auto min-h-11 w-full items-center justify-between gap-2 rounded-xl px-1 py-0 text-left font-normal hover:bg-transparent lg:min-h-9"
        :aria-label="open ? `${title} einklappen` : `${title} ausklappen`"
      >
        <h2 class="min-w-0 font-display font-semibold wrap-anywhere text-foreground">{{ title }}</h2>
        <span class="flex shrink-0 items-center gap-1.5">
          <UBadge color="primary" variant="soft" class="tabular-nums">{{ items.length }}</UBadge>
          <span class="grid size-8 place-items-center rounded-full">
            <UIcon
              name="i-lucide-chevron-down"
              class="size-4 text-muted transition-transform duration-200"
              :class="{ 'rotate-180': open }"
              aria-hidden="true"
            />
          </span>
        </span>
      </UButton>
      <template #content>
        <div class="space-y-3">
          <slot />
          <ul v-if="items.length" class="divide-y divide-hairline/80">
            <li
              v-for="(item, index) in items.slice(0, count)"
              :key="index"
              class="grid gap-1 py-2 wrap-anywhere"
            >
              <NuxtLink v-if="item.to" :to="item.to" class="underline">{{ item.title }}</NuxtLink
              ><span v-else>{{ item.title }}</span>
              <span v-if="item.detail" class="text-muted">{{ item.detail }}</span>
            </li>
          </ul>
          <p v-else class="text-muted">Keine Einträge.</p>
          <template v-if="count < items.length">
            <p class="text-xs text-muted tabular-nums">
              {{ Math.min(count, items.length) }} von {{ items.length }} angezeigt
            </p>
            <InfiniteSentinel :key="count" @visible="count += 8" />
          </template>
        </div>
      </template>
    </UCollapsible>
    <template v-else>
      <div class="flex items-center justify-between gap-2">
        <h2 class="min-w-0 font-display font-semibold wrap-anywhere">{{ title }}</h2>
        <UBadge color="primary" variant="soft" class="shrink-0 tabular-nums">{{ items.length }}</UBadge>
      </div>
      <slot />
      <ul v-if="items.length" class="divide-y divide-hairline/80">
        <li v-for="(item, index) in items.slice(0, count)" :key="index" class="grid gap-1 py-2 wrap-anywhere">
          <NuxtLink v-if="item.to" :to="item.to" class="underline">{{ item.title }}</NuxtLink
          ><span v-else>{{ item.title }}</span>
          <span v-if="item.detail" class="text-muted">{{ item.detail }}</span>
        </li>
      </ul>
      <p v-else class="text-muted">Keine Einträge.</p>
      <template v-if="count < items.length">
        <p class="text-xs text-muted tabular-nums">
          {{ Math.min(count, items.length) }} von {{ items.length }} angezeigt
        </p>
        <InfiniteSentinel :key="count" @visible="count += 8" />
      </template>
    </template>
  </UCard>
</template>
