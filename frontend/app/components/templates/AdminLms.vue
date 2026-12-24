<script setup lang="ts">
import { ref, shallowRef } from 'vue'
import {
  type AdminContext,
  type LmsSetting,
  adminFailure,
  readLmsSetting,
  updateLmsSetting,
} from '~/lib/admin'
import { portalCardClass } from '~/lib/tones'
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
    <UCard :class="portalCardClass({ accent: 'lilac' })" :ui="{ body: 'grid min-w-0 gap-4 p-5' }">
      <UAlert
        v-if="message"
        :color="messageTone === 'destructive' ? 'error' : messageTone"
        variant="subtle"
        :role="messageTone === 'destructive' ? 'alert' : 'status'"
        :description="message"
      />
      <AsyncState v-if="failed" :state="failed" @retry="load" />
      <AsyncState v-else-if="!state" state="loading" />
      <template v-else>
        <div class="flex flex-wrap items-center gap-2">
          <UBadge :color="state.enabled ? 'success' : 'neutral'" variant="subtle">{{
            state.enabled ? 'LMS aktiv' : 'LMS deaktiviert'
          }}</UBadge>
          <span class="text-sm text-muted-foreground tabular-nums">Version {{ state.version }}</span>
        </div>
        <UAlert
          v-if="review"
          color="warning"
          variant="subtle"
          role="status"
          :description="
            state.enabled
              ? 'LMS deaktivieren? Für neue Kurse werden keine Kurschats automatisch erstellt. Bestehende Chats bleiben erhalten.'
              : 'LMS für die gesamte Installation aktivieren?'
          "
        />
        <div class="flex flex-wrap gap-2">
          <UButton
            v-if="!review"
            type="button"
            color="primary"
            variant="solid"
            class="rounded-full"
            @click="review = true"
            >{{ state.enabled ? 'LMS deaktivieren' : 'LMS aktivieren' }}</UButton
          >
          <template v-else
            ><UButton
              type="button"
              color="primary"
              variant="solid"
              class="rounded-full"
              :disabled="busy"
              @click="save"
              >Änderung bestätigen</UButton
            ><UButton
              type="button"
              color="neutral"
              variant="outline"
              class="rounded-full"
              :disabled="busy"
              @click="review = false"
              >Abbrechen</UButton
            ></template
          >
        </div>
      </template>
    </UCard>
  </section>
</template>
