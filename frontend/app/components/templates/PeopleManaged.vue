<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { managedProfile, type Managed } from '~/lib/managed-account'
import type { Person } from '~/lib/people-directory'
import type { PeopleContext } from '~/lib/people-details'
import Alert from '~/components/ui/Alert.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Select from '~/components/ui/Select.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
const { ctx, person } = defineProps<{ ctx: PeopleContext; person: Person }>()
const emit = defineEmits<{ busy: [value: boolean]; saved: [] }>()
const original = ref<Managed>(),
  draft = ref<Managed>(),
  busy = ref(false),
  failed = ref(false),
  message = ref('')
const zones = Intl.supportedValuesOf('timeZone')
async function run(save = false) {
  if (busy.value || ctx.signal.aborted) return
  busy.value = true
  emit('busy', true)
  failed.value = false
  message.value = ''
  try {
    const change =
      save && original.value && draft.value ? { original: original.value, draft: draft.value } : undefined
    const current = await managedProfile(ctx, person, change)
    original.value = current
    draft.value = { ...current }
    if (change) emit('saved')
  } catch {
    if (save) message.value = 'Speichern nicht bestätigt. Bitte aktuellen Stand prüfen.'
    else failed.value = true
  } finally {
    busy.value = false
    emit('busy', false)
  }
}
onMounted(() => run())
</script>
<template>
  <Card accent="mint" class="m-4 grid min-w-0 gap-3 rounded-2xl p-4">
    <h3 class="font-display font-semibold">Kontoprofil bearbeiten</h3>
    <AsyncState v-if="!draft || failed" :state="failed ? 'unavailable' : 'loading'" @retry="run()" />
    <form v-else class="grid gap-3" @submit.prevent="run(true)">
      <label class="grid gap-1 text-sm font-medium"
        >Anzeigename<Input v-model="draft.display_name" required maxlength="120" :disabled="busy"
      /></label>
      <label class="grid gap-1 text-sm font-medium"
        >Sprache<Select v-model="draft.locale" :disabled="busy"
          ><option value="de">Deutsch</option>
          <option value="en">English</option></Select
        ></label
      >
      <label class="grid gap-1 text-sm font-medium"
        >Zeitzone<Select v-model="draft.time_zone" :disabled="busy">
          <option v-for="zone in new Set([draft.time_zone, 'UTC', ...zones])" :key="zone" :value="zone">
            {{ zone }}
          </option>
        </Select></label
      >
      <div class="flex flex-wrap gap-2">
        <Button type="submit" shape="pill" :disabled="busy || !draft.display_name.trim()"
          >Änderungen speichern</Button
        ><Button variant="outline" shape="pill" :disabled="busy" @click="run()">Neu laden</Button>
      </div>
      <Alert v-if="message" tone="info">{{ message }}</Alert>
    </form>
  </Card>
</template>
