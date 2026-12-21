<script setup lang="ts">
import { ref, watch } from 'vue'
import Button from '~/components/ui/Button.vue'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
const props = defineProps<{ title: string; items: { title: string; detail: string; to: string }[] }>()
const count = ref(8)
watch(
  () => props.items,
  () => {
    count.value = 8
  },
)
</script>
<template>
  <Card class="min-w-0 space-y-3 self-start p-4 text-sm">
    <div class="flex items-center justify-between gap-2">
      <h2 class="font-semibold">{{ title }}</h2>
      <Badge>{{ items.length }}</Badge>
    </div>
    <slot />
    <ul v-if="items.length" class="divide-y">
      <li v-for="(item, index) in items.slice(0, count)" :key="index" class="grid gap-1 py-2 wrap-anywhere">
        <NuxtLink v-if="item.to" :to="item.to" class="underline">{{ item.title }}</NuxtLink><span v-else>{{
          item.title
        }}</span>
        <span v-if="item.detail" class="text-muted-foreground">{{ item.detail }}</span>
      </li>
    </ul>
    <p v-else class="text-muted-foreground">Keine Einträge.</p>
    <Button v-if="count < items.length" size="sm" variant="outline" @click="count += 8"
      >Weitere anzeigen</Button
    >
  </Card>
</template>
