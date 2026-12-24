<script setup lang="ts">
import { Check, Link2 } from 'lucide-vue-next'
import { computed, onScopeDispose, ref, watch } from 'vue'
import { useLocale } from '~/composables/useLocale'
import { displayRange, visible, type Announcement } from '~/lib/announcements'
import Badge from '~/components/ui/Badge.vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
const props = defineProps<{
  item: Announcement
  busy: boolean
  selectable?: boolean
  selected?: boolean
  forceVisible?: boolean
}>()
defineEmits<{
  acknowledge: [value: Announcement]
  'toggle-select': [id: string]
}>()
const { isEnglish } = useLocale()
const overrideEnglish = ref<boolean>()
const english = computed(() => overrideEnglish.value ?? isEnglish.value)
const active = ref(false)
const copied = ref(false)
let copyTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copyTimer))
watch(
  [() => props.item, () => props.forceVisible],
  ([item, force], _, cleanup) => {
    const tick = () => {
      active.value = Boolean(force) || visible(item)
      if (force) return
      const next = [Date.parse(item.starts_at), Date.parse(item.ends_at)].find((t) => t > Date.now())
      if (next) timer = setTimeout(tick, Math.min(2147483647, Math.max(1, next - Date.now())))
    }
    let timer: ReturnType<typeof setTimeout> | undefined
    tick()
    cleanup(() => clearTimeout(timer))
  },
  { immediate: true },
)
async function copyLink() {
  if (typeof window === 'undefined' || !navigator.clipboard?.writeText) return
  try {
    const url = new URL('/announcements?revision=' + props.item.id, window.location.origin).toString()
    await navigator.clipboard.writeText(url)
    copied.value = true
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => {
      copied.value = false
    }, 2000)
  } catch {
    /* Clipboard access may be denied in restricted browser contexts. */
  }
}
</script>
<template>
  <Card
    v-if="active"
    :id="'announcement-' + item.id"
    :accent="item.important ? 'peach' : 'blue'"
    class="list-row-virtual space-y-3 rounded-2xl wrap-anywhere"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-2">
        <Checkbox
          v-if="selectable"
          :model-value="!!selected"
          :disabled="busy"
          :aria-label="'Ankündigung auswählen: ' + (english ? item.title_en : item.title_de)"
          class="min-h-8 shrink-0"
          @update:model-value="$emit('toggle-select', item.id)"
        />
        <Badge :variant="item.important ? 'warning' : 'tone'">{{
          item.important ? 'Wichtig' : 'Information'
        }}</Badge>
      </div>
      <div class="flex flex-wrap items-center gap-1">
        <Button size="sm" shape="pill" variant="ghost" @click="copyLink">
          <Check v-if="copied" class="size-3.5" aria-hidden="true" />
          <Link2 v-else class="size-3.5" aria-hidden="true" />
          {{ copied ? 'Link kopiert' : 'Link kopieren' }}
        </Button>
        <Button size="sm" shape="pill" variant="ghost" @click="overrideEnglish = !english">{{
          english ? 'Deutsch' : 'English'
        }}</Button>
      </div>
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
