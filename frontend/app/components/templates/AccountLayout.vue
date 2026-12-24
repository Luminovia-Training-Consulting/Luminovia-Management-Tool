<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { ArrowUp, ArrowDown } from 'lucide-vue-next'
import type { DashboardPreferences, WidgetId } from '../../../shared/settings/personal-schema'
import { readPreference, savePreference, reorderLayout, type SettingsContext } from '~/lib/account-settings'
import { invalidatePortalQueries } from '~/lib/query-client'
import AsyncState from '~/components/molecules/AsyncState.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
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
  <Card accent="peach" class="grid gap-3 rounded-2xl p-5">
    <h2 class="font-display text-lg font-semibold tracking-tight">Übersicht</h2>
    <AsyncState v-if="busy && !draft" state="loading" />
    <ol v-else-if="draft" class="divide-y">
      <li v-for="(key, index) in widgets" :key="key" class="flex items-center justify-between gap-2 py-1">
        <Checkbox
          :model-value="!draft.hidden_widgets.includes(key)"
          :disabled="busy || !ctx.writable"
          @update:model-value="toggle(key, $event)"
          >{{ key === 'teaching_day' ? 'Unterrichtstag' : 'Nachverfolgung' }}</Checkbox
        >
        <Button
          variant="outline"
          size="icon"
          :aria-label="index ? 'Nach oben' : 'Nach unten'"
          :disabled="busy || !ctx.writable"
          @click="draft = reorderLayout(draft)"
          ><ArrowUp v-if="index" /><ArrowDown v-else
        /></Button>
      </li>
    </ol>
    <Alert v-if="message" :tone="messageTone">{{ message }}</Alert>
    <div class="flex flex-wrap gap-2">
      <Button v-if="draft" :disabled="busy || !ctx.writable" @click="request(true)"
        >Übersicht speichern</Button
      >
      <Button variant="outline" :disabled="busy" @click="request()">{{
        draft ? 'Neu laden' : 'Übersicht anpassen'
      }}</Button>
    </div>
  </Card>
</template>
