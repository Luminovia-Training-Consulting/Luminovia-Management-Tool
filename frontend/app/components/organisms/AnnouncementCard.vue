<script setup lang="ts">
import { ref, watch } from 'vue'
import { displayRange, visible, type Announcement } from '~/lib/announcements'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{ item: Announcement; busy: boolean }>()
defineEmits<{ acknowledge: [value: Announcement] }>()
const english = ref(false)
const active = ref(false)
watch(
  () => props.item,
  (item, _, cleanup) => {
    const tick = () => {
      active.value = visible(item)
      const next = [Date.parse(item.starts_at), Date.parse(item.ends_at)].find((t) => t > Date.now())
      if (next) timer = setTimeout(tick, Math.min(2147483647, Math.max(1, next - Date.now())))
    }
    let timer: ReturnType<typeof setTimeout> | undefined
    tick()
    cleanup(() => clearTimeout(timer))
  },
  { immediate: true },
)
</script>
<template>
  <Card
    v-if="active"
    :id="'announcement-' + item.id"
    class="space-y-3 [overflow-wrap:anywhere]"
    :class="{ 'border-primary': item.important }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <strong class="text-sm text-primary">{{ item.important ? 'Wichtig' : 'Information' }}</strong><Button
        size="sm"
        variant="ghost"
        @click="english = !english"
        >{{ english ? 'Deutsch' : 'English' }}</Button
      >
    </div>
    <div :lang="english ? 'en' : 'de'">
      <h2 class="text-lg font-semibold">{{ english ? item.title_en : item.title_de }}</h2>
      <p class="mt-2 whitespace-pre-wrap">{{ english ? item.body_en : item.body_de }}</p>
    </div>
    <footer class="flex flex-wrap items-center justify-between gap-2">
      <p class="text-sm text-muted-foreground">{{ displayRange(item) }}</p>
      <Button
        variant="secondary"
        :disabled="busy || !!item.acknowledged_at"
        @click="$emit('acknowledge', item)"
        >{{ item.acknowledged_at ? 'Bestätigt' : 'Gelesen bestätigen' }}</Button
      >
    </footer>
  </Card>
</template>
