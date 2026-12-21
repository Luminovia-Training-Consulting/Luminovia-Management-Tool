<script setup lang="ts">
import { ref, onScopeDispose } from 'vue'
import { takeover, type TakeoverKind } from '~/lib/takeover'
import type { RequestContext } from '~/lib/scoped-rpc'
import Button from '~/components/ui/Button.vue'
const props = defineProps<{ ctx: RequestContext; kind: TakeoverKind; id: string }>()
const controller = new AbortController()
onScopeDispose(() => controller.abort())
const ctx = { ...props.ctx, signal: AbortSignal.any([controller.signal, props.ctx.signal]) }
const busy = ref(false),
  current = ref<boolean>(),
  notice = ref(''),
  confirmation = ref(false)
async function load(save = false) {
  if (busy.value || (save && (current.value === undefined || !confirmation.value))) return
  busy.value = true
  notice.value = ''
  try {
    current.value = await takeover(ctx, props.kind, props.id, save ? current.value : undefined)
    if (save) notice.value = 'Einstellung gespeichert.'
  } catch {
    current.value = undefined
    notice.value = 'Keine Bestätigung. Bitte Berechtigung und aktuellen Stand prüfen.'
  } finally {
    confirmation.value = false
    busy.value = false
  }
}
</script>
<template>
  <div class="grid justify-items-start gap-2 text-sm">
    <Button v-if="current === undefined" variant="outline" size="sm" :disabled="busy" @click="load()"
      >Ausnahme zur Kursübernahme prüfen</Button
    >
    <template v-else>
      <p>
        <strong>Ausnahme zur Kursübernahme · {{ current ? 'aktiv' : 'inaktiv' }}</strong>
      </p>
      <p>
        Bei aktiver Ausnahme
        {{
          kind === 'lecturer'
            ? 'kann diese Lehrkraft Kurse ohne Vertrag und Lebenslauf übernehmen.'
            : 'entfällt die Dokumentenprüfung für die Zuweisung bei diesem Unternehmen.'
        }}
        Termine und Zugriffsrechte werden weiterhin geprüft.
      </p>
      <Button v-if="!confirmation" variant="outline" @click="confirmation = true">{{
        current ? 'Ausnahme aufheben' : 'Ausnahme erlauben'
      }}</Button>
      <div v-else class="flex flex-wrap gap-2">
        <Button :disabled="busy" @click="load(true)">Änderung bestätigen</Button
        ><Button :disabled="busy" variant="ghost" @click="confirmation = false">Abbrechen</Button>
      </div>
    </template>
    <p v-if="notice" role="status">{{ notice }}</p>
  </div>
</template>
