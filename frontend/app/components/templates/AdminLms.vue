<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import {
  type AdminContext,
  type LmsSetting,
  adminFailure,
  readLmsSetting,
  updateLmsSetting,
} from '~/lib/admin'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const props = defineProps<{ ctx: AdminContext }>()
const state = shallowRef<LmsSetting>()
const failed = ref<'denied' | 'unavailable'>()
const review = ref(false)
const busy = ref(false)
const message = ref('')
async function load() {
  state.value = undefined
  failed.value = undefined
  review.value = false
  message.value = ''
  try {
    state.value = await readLmsSetting(props.ctx)
  } catch (cause) {
    failed.value = adminFailure(cause)
  }
}
void load()
async function save() {
  if (!state.value || !review.value || busy.value) return
  busy.value = true
  try {
    state.value = await updateLmsSetting(props.ctx, state.value)
    if (!props.ctx.signal.aborted) message.value = 'Verfügbarkeit gespeichert.'
  } catch {
    state.value = undefined
    failed.value = 'unavailable'
    message.value = 'Änderung nicht bestätigt. Bitte lade die aktuelle Einstellung.'
  } finally {
    busy.value = review.value = false
  }
}
</script>
<template>
  <Card accent="lilac" class="grid min-w-0 gap-4 rounded-2xl p-5">
    <h2 class="font-display text-2xl font-semibold tracking-tight">Lernplattform</h2>
    <p>
      Die Einstellung gilt für alle Kurse dieser Installation und steuert den Zugang zu Lernmaterial,
      Zusammenarbeit und Lernanalysen.
    </p>
    <p v-if="message" role="status">{{ message }}</p>
    <AsyncState v-if="failed" :state="failed" @retry="load" />
    <AsyncState v-else-if="!state" state="loading" />
    <template v-else>
      <strong>{{ state.enabled ? 'LMS aktiv' : 'LMS deaktiviert' }} · Version {{ state.version }}</strong>
      <p v-if="review">
        {{
          state.enabled
            ? 'LMS deaktivieren? Für neue Kurse werden keine Kurschats automatisch erstellt. Bestehende Chats bleiben erhalten.'
            : 'LMS für die gesamte Installation aktivieren?'
        }}
      </p>
      <div class="flex flex-wrap gap-2">
        <Button v-if="!review" @click="review = true">{{
          state.enabled ? 'LMS deaktivieren' : 'LMS aktivieren'
        }}</Button>
        <template v-else
          ><Button :disabled="busy" @click="save">Änderung bestätigen</Button
          ><Button :disabled="busy" variant="outline" @click="review = false">Abbrechen</Button></template
        >
      </div>
    </template>
  </Card>
</template>
