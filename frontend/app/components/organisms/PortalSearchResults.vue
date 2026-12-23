<script setup lang="ts">
import { ArrowUpRight } from 'lucide-vue-next'
import { RouterLink } from 'vue-router'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import { categories, type SearchItem } from '~/lib/portal-search'
defineProps<{ items: readonly SearchItem[]; more: boolean; busy: boolean }>()
defineEmits<{ more: [] }>()
</script>
<template>
  <section aria-label="Suchergebnisse" class="grid gap-3">
    <p role="status" class="text-sm text-muted-foreground tabular-nums">
      {{ items.length }} Treffer angezeigt
    </p>
    <Card accent="sky" class="divide-y divide-hairline/80 overflow-hidden rounded-2xl p-0">
      <RouterLink
        v-for="item in items"
        :key="item.kind + ':' + item.id"
        :to="item.url"
        class="list-row-virtual flex items-center gap-3 p-4 transition-colors hover:bg-accent/70"
      >
        <span class="flex min-w-0 flex-1 flex-col items-start gap-1 wrap-anywhere">
          <Badge variant="tone">{{ categories[item.kind] }}</Badge>
          <strong class="font-display font-semibold">{{ item.title }}</strong>
          <span v-if="item.detail" class="text-sm text-muted-foreground">{{ item.detail }}</span></span
        >
        <ArrowUpRight aria-hidden="true" class="size-4 shrink-0 text-muted-foreground" />
      </RouterLink>
    </Card>
    <InfiniteSentinel v-if="more && !busy" @visible="$emit('more')" />
    <p v-else-if="more && busy" role="status" class="text-center text-sm text-muted-foreground">
      Weitere Treffer werden geladen …
    </p>
  </section>
</template>
