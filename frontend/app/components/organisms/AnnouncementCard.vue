<script setup lang="ts">
import { computed, onScopeDispose, ref, watch } from 'vue'
import { useLocale } from '~/composables/useLocale'
import { displayRange, visible, type Announcement } from '~/lib/announcements'
import { portalCardClass } from '~/lib/tones'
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
const windowState = ref<'active' | 'expired' | 'upcoming'>('expired')
const copied = ref(false)
let copyTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copyTimer))
watch(
  [() => props.item, () => props.forceVisible],
  ([item, force], _, cleanup) => {
    const tick = () => {
      const now = Date.now()
      const isVisible = visible(item, now)
      const isExpired = Date.parse(item.ends_at) <= now
      windowState.value = isVisible ? 'active' : isExpired ? 'expired' : 'upcoming'
      active.value = Boolean(force) || isVisible
      const next = [Date.parse(item.starts_at), Date.parse(item.ends_at)].find((t) => t > now)
      if (next) timer = setTimeout(tick, Math.min(2147483647, Math.max(1, next - now)))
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
  <UCard
    v-if="active"
    :id="'announcement-' + item.id"
    :class="[
      portalCardClass({ accent: item.important ? 'peach' : 'blue' }),
      'list-row-virtual wrap-anywhere',
    ]"
    :ui="{ body: 'space-y-3' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap items-center gap-2">
        <UCheckbox
          v-if="selectable"
          :model-value="!!selected"
          :disabled="busy"
          :aria-label="'Ankündigung auswählen: ' + (english ? item.title_en : item.title_de)"
          class="min-h-8 shrink-0"
          @update:model-value="$emit('toggle-select', item.id)"
        />
        <UBadge
          :color="item.important ? 'warning' : 'primary'"
          variant="subtle"
          :class="!item.important ? 'bg-tone/15 text-tone ring-tone/30' : undefined"
          >{{ item.important ? 'Wichtig' : 'Information' }}</UBadge
        >
      </div>
      <div class="flex flex-wrap items-center gap-1">
        <UButton
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          :icon="copied ? 'i-lucide-check' : 'i-lucide-link-2'"
          @click="copyLink"
        >
          {{ copied ? 'Link kopiert' : 'Link kopieren' }}
        </UButton>
        <UButton
          size="sm"
          color="neutral"
          variant="ghost"
          class="rounded-full"
          @click="overrideEnglish = !english"
          >{{ english ? 'Deutsch' : 'English' }}</UButton
        >
      </div>
    </div>
    <div :lang="english ? 'en' : 'de'">
      <h3 class="font-display text-lg font-semibold">{{ english ? item.title_en : item.title_de }}</h3>
      <p class="mt-2 whitespace-pre-wrap text-sm leading-relaxed">
        {{ english ? item.body_en : item.body_de }}
      </p>
    </div>
    <footer class="flex flex-wrap items-center justify-between gap-2">
      <p class="text-sm text-muted tabular-nums">{{ displayRange(item) }}</p>
      <UButton
        :color="item.acknowledged_at || windowState !== 'active' ? 'neutral' : 'primary'"
        variant="soft"
        class="rounded-full"
        :disabled="busy || !!item.acknowledged_at || windowState !== 'active'"
        @click="$emit('acknowledge', item)"
        >{{
          item.acknowledged_at
            ? 'Bestätigt'
            : windowState === 'active'
              ? 'Gelesen bestätigen'
              : windowState === 'expired'
                ? 'Abgelaufen'
                : 'Noch nicht aktiv'
        }}</UButton
      >
    </footer>
  </UCard>
</template>
