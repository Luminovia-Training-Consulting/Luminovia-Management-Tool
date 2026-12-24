<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import type { DashboardPreferences, WidgetId } from '../../../shared/settings/personal-schema'
import { readPreference, savePreference, reorderLayout, type SettingsContext } from '~/lib/account-settings'
import { invalidatePortalQueries } from '~/lib/query-client'
import { portalCardClass } from '~/lib/tones'
import AsyncState from '~/components/molecules/AsyncState.vue'
const { ctx } = defineProps<{ ctx: SettingsContext }>()
const draft = ref<DashboardPreferences>(),
  message = ref(''),
  messageTone = ref<'success' | 'destructive'>('success'),
  busy = ref(false)
const widgets = computed(
  () => draft.value?.widget_order.filter((key) => key === 'teaching_day' || key === 'followups') ?? [],
)
function toggle(key: WidgetId, visible: boolean) {
  if (!draft.value || !ctx.writable) return
  const hidden = new Set(draft.value.hidden_widgets)
  if (visible) hidden.delete(key)
  else hidden.add(key)
  draft.value.hidden_widgets = [...hidden]
}
async function request(save = false) {
  if (busy.value || ctx.signal.aborted || (save && !ctx.writable)) return
  busy.value = true
  message.value = ''
  try {
    const next =
      save && draft.value
        ? await savePreference(ctx, 'dashboard_preferences', draft.value)
        : await readPreference(ctx, 'dashboard_preferences')
    if (ctx.signal.aborted) return
    draft.value = next
    if (save) {
      invalidatePortalQueries('dashboard:layout')
      invalidatePortalQueries('sr:dashboard:layout')
      messageTone.value = 'success'
      message.value = 'Übersicht gespeichert.'
    }
  } catch {
    if (ctx.signal.aborted) return
    messageTone.value = 'destructive'
    message.value = save
      ? 'Übersicht nicht gespeichert. Lade die aktuelle Version, um Änderungen abzugleichen.'
      : 'Übersicht konnte nicht geladen werden.'
  } finally {
    if (!ctx.signal.aborted) busy.value = false
  }
}
onMounted(() => void request())
</script>
<template>
  <UCard :class="portalCardClass({ accent: 'peach' })" :ui="{ body: 'grid gap-3 p-5' }">
    <h2 class="font-display text-lg font-semibold tracking-tight">Übersicht</h2>
    <AsyncState v-if="busy && !draft" state="loading" />
    <ol v-else-if="draft" class="divide-y">
      <li v-for="(key, index) in widgets" :key="key" class="flex items-center justify-between gap-2 py-1">
        <UCheckbox
          :model-value="!draft.hidden_widgets.includes(key)"
          :disabled="busy || !ctx.writable"
          :label="key === 'teaching_day' ? 'Unterrichtstag' : 'Nachverfolgung'"
          @update:model-value="toggle(key, $event === true)"
        />
        <UButton
          color="neutral"
          variant="outline"
          size="md"
          square
          class="size-11 justify-center"
          :icon="index ? 'i-lucide-arrow-up' : 'i-lucide-arrow-down'"
          :aria-label="index ? 'Nach oben' : 'Nach unten'"
          :disabled="busy || !ctx.writable"
          @click="draft = reorderLayout(draft)"
        />
      </li>
    </ol>
    <UAlert
      v-if="message"
      :color="messageTone === 'destructive' ? 'error' : 'success'"
      variant="subtle"
      :role="messageTone === 'destructive' ? 'alert' : 'status'"
      :description="message"
    />
    <div class="flex flex-wrap gap-2">
      <UButton v-if="draft" color="primary" :disabled="busy || !ctx.writable" @click="request(true)"
        >Übersicht speichern</UButton
      >
      <UButton color="neutral" variant="outline" :disabled="busy" @click="request()">{{
        draft ? 'Neu laden' : 'Übersicht anpassen'
      }}</UButton>
    </div>
  </UCard>
</template>
