<script setup lang="ts">
import { Send } from 'lucide-vue-next'
import { ref, onScopeDispose } from 'vue'
import { createTicket, categories, relations, supportFailure, type Draft, type Desk } from '~/lib/support'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'
const props = defineProps<{ ctx: Desk }>()
const emit = defineEmits<{ created: [id: string] }>()
const draft = ref<Draft>({
  title: '',
  description: '',
  category: 'general',
  course_run_id: '',
  claim_id: '',
  organisation_id: '',
})
const keys = new Map<string, string>()
const error = ref('')
const busy = ref(false)
const ctrl = new AbortController()
onScopeDispose(() => ctrl.abort())
async function submit() {
  if (busy.value) return
  const signal = AbortSignal.any([ctrl.signal, props.ctx.signal])
  busy.value = true
  error.value = ''
  try {
    const signature = JSON.stringify(draft.value)
    const key = keys.get(signature) ?? crypto.randomUUID()
    keys.set(signature, key)
    const id = await createTicket({ ...props.ctx, signal }, draft.value, key)
    if (!signal.aborted) emit('created', id)
  } catch (cause) {
    if (!signal.aborted) error.value = supportFailure(cause)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <Card accent="pink" class="max-w-3xl rounded-2xl p-5">
    <form class="grid min-w-0 gap-4" @submit.prevent="submit">
      <label class="grid gap-1 text-sm font-medium"
        >Titel<Input v-model="draft.title" maxlength="200" required :disabled="busy"
      /></label>
      <label class="grid gap-1 text-sm font-medium"
        >Kategorie<Select v-model="draft.category" :disabled="busy"
          ><option v-for="(label, key) in categories" :key="key" :value="key">{{ label }}</option></Select
        ></label
      >
      <label class="grid gap-1 text-sm font-medium"
        >Beschreibung<Textarea
          v-model="draft.description"
          rows="7"
          maxlength="12000"
          required
          :disabled="busy"
      /></label>
      <p class="text-sm text-muted-foreground">
        Keine Passwörter oder Zugangsschlüssel eintragen. Dateien lassen sich nach der Erstellung anhängen.
      </p>
      <template v-for="[key, source, label] in relations" :key="key">
        <label v-if="ctx.context[source].length" class="grid gap-1 text-sm font-medium"
          >{{ label }} (optional)<Select v-model="draft[key]" :disabled="busy"
            ><option value="">Keine Verknüpfung</option>
            <option v-for="row in ctx.context[source]" :key="row.id" :value="row.id">
              {{ row.label }}
            </option></Select
          ></label
        >
      </template>
      <Alert v-if="error" tone="destructive">{{ error }}</Alert>
      <Button
        type="submit"
        variant="brand"
        shape="pill"
        class="justify-self-start"
        :disabled="busy || !draft.title.trim() || !draft.description.trim()"
        ><Send aria-hidden="true" />Ticket erstellen</Button
      >
    </form>
  </Card>
</template>
