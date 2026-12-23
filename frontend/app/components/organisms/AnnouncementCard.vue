<script setup lang="ts">
import { ref, watch } from 'vue'
import { displayRange, visible, type Announcement } from '~/lib/announcements'
import Badge from '~/components/ui/Badge.vue'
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
    :accent="item.important ? 'peach' : 'blue'"
    class="list-row-virtual space-y-3 rounded-2xl wrap-anywhere"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <Badge :variant="item.important ? 'warning' : 'tone'">{{
        item.important ? 'Wichtig' : 'Information'
      }}</Badge>
      <Button size="sm" shape="pill" variant="ghost" @click="english = !english">{{
        english ? 'Deutsch' : 'English'
      }}</Button>
    </div>
    <div :lang="english ? 'en' : 'de'">
      <h3 class="font-display text-lg font-semibold">{{ english ? item.title_en : item.title_de }}</h3>
      <p class="mt-2 whitespace-pre-wrap text-sm leading-relaxed">
        {{ english ? item.body_en : item.body_de }}
      </p>
    </div>
    <footer class="flex flex-wrap items-center justify-between gap-2">
      <p class="text-sm text-muted-foreground tabular-nums">{{ displayRange(item) }}</p>
      <Button
        :variant="item.acknowledged_at ? 'secondary' : 'tinted'"
        shape="pill"
        :disabled="busy || !!item.acknowledged_at"
        @click="$emit('acknowledge', item)"
        >{{ item.acknowledged_at ? 'Bestätigt' : 'Gelesen bestätigen' }}</Button
      >
    </footer>
  </Card>
</template>
