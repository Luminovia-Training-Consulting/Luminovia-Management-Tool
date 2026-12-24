<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import {
  type AdminContext,
  type LmsSetting,
  adminFailure,
  readLmsSetting,
  updateLmsSetting,
} from '~/lib/admin'
import Alert from '~/components/ui/Alert.vue'
import Badge from '~/components/ui/Badge.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useInstallation } from '~/composables/useInstallation'
const props = defineProps<{ ctx: AdminContext }>()
const { refresh: refreshInstallation } = useInstallation()
const state = shallowRef<LmsSetting>()
const failed = ref<'denied' | 'unavailable'>()
const review = ref(false)
const busy = ref(false)
const message = ref('')
const messageTone = ref<'success' | 'destructive'>('success')
async function load() {
  if (props.ctx.signal.aborted) return
  state.value = undefined
  failed.value = undefined
  review.value = false
  message.value = ''
  try {
    const next = await readLmsSetting(props.ctx)
    if (!props.ctx.signal.aborted) state.value = next
  } catch (cause) {
    if (!props.ctx.signal.aborted) failed.value = adminFailure(cause)
  }
}
void load()
async function save() {
  if (!state.value || !review.value || busy.value || props.ctx.signal.aborted) return
  busy.value = true
  message.value = ''
  try {
    const saved = await updateLmsSetting(props.ctx, state.value)
    if (props.ctx.signal.aborted) return
    state.value = saved
    refreshInstallation()
    messageTone.value = 'success'
    message.value = 'Verfügbarkeit gespeichert.'
  } catch (cause) {
    if (props.ctx.signal.aborted) return
    state.value = undefined
    const reason = adminFailure(cause)
    failed.value = reason
    messageTone.value = 'destructive'
    message.value =
      reason === 'denied'
        ? 'Keine Berechtigung zum Ändern der Lernplattform-Einstellung.'
        : 'Änderung nicht bestätigt. Bitte lade die aktuelle Einstellung.'
  } finally {
    if (!props.ctx.signal.aborted) busy.value = review.value = false
  }
}
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      :level="2"
      accent="lilac"
      title="Lernplattform"
      description="Die Einstellung gilt für alle Kurse dieser Installation und steuert den Zugang zu Lernmaterial, Zusammenarbeit und Lernanalysen."
    />
    <Card accent="lilac" class="grid min-w-0 gap-4 rounded-2xl p-5">
      <Alert v-if="message" :tone="messageTone">{{ message }}</Alert>
      <AsyncState v-if="failed" :state="failed" @retry="load" />
      <AsyncState v-else-if="!state" state="loading" />
      <template v-else>
        <div class="flex flex-wrap items-center gap-2">
          <Badge :variant="state.enabled ? 'success' : 'neutral'">{{
            state.enabled ? 'LMS aktiv' : 'LMS deaktiviert'
          }}</Badge>
          <span class="text-sm text-muted-foreground tabular-nums">Version {{ state.version }}</span>
        </div>
        <Alert v-if="review" tone="warning">
          {{
            state.enabled
              ? 'LMS deaktivieren? Für neue Kurse werden keine Kurschats automatisch erstellt. Bestehende Chats bleiben erhalten.'
              : 'LMS für die gesamte Installation aktivieren?'
          }}
        </Alert>
        <div class="flex flex-wrap gap-2">
          <Button v-if="!review" shape="pill" @click="review = true">{{
            state.enabled ? 'LMS deaktivieren' : 'LMS aktivieren'
          }}</Button>
          <template v-else
            ><Button shape="pill" :disabled="busy" @click="save">Änderung bestätigen</Button
            ><Button shape="pill" :disabled="busy" variant="outline" @click="review = false"
              >Abbrechen</Button
            ></template
          >
        </div>
      </template>
    </Card>
  </section>
</template>
