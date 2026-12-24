<script setup lang="ts">
import { RouterLink } from 'vue-router'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import { categories, type SearchItem } from '~/lib/portal-search'
import { portalCardClass } from '~/lib/tones'
defineProps<{ items: readonly SearchItem[]; more: boolean; busy: boolean }>()
defineEmits<{ more: [] }>()
</script>
<template>
  <section aria-label="Suchergebnisse" class="grid gap-3">
    <p role="status" class="text-sm text-muted-foreground tabular-nums">
      {{ items.length }} Treffer angezeigt
    </p>
    <UCard
      :class="[portalCardClass({ accent: 'sky' }), 'overflow-hidden']"
      :ui="{ body: 'divide-y divide-hairline/80 p-0 sm:p-0' }"
    >
      <RouterLink
        v-for="item in items"
        :key="item.kind + ':' + item.id"
        :to="item.url"
        class="list-row-virtual flex items-center gap-3 p-4 transition-colors hover:bg-accent/70"
      >
        <span class="flex min-w-0 flex-1 flex-col items-start gap-1 wrap-anywhere">
          <UBadge
            color="neutral"
            variant="subtle"
            class="bg-tone/15 text-tone ring-1 ring-inset ring-tone/30"
            >{{ categories[item.kind] }}</UBadge
          >
          <strong class="font-display font-semibold">{{ item.title }}</strong>
          <span v-if="item.detail" class="text-sm text-muted-foreground">{{ item.detail }}</span></span
        >
        <UIcon
          name="i-lucide-arrow-up-right"
          aria-hidden="true"
          class="size-4 shrink-0 text-muted-foreground"
        />
      </RouterLink>
    </UCard>
    <InfiniteSentinel v-if="more && !busy" @visible="$emit('more')" />
    <p v-else-if="more && busy" role="status" class="text-center text-sm text-muted-foreground">
      Weitere Treffer werden geladen …
    </p>
  </section>
</template>
