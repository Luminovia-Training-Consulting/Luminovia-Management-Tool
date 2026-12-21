<script setup lang="ts">
import { ref, watch } from 'vue'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import StatusNotice from '~/components/atoms/StatusNotice.vue'
import type { LtiTool, LtiToolDraft } from '~/lib/lti'

const props = defineProps<{
  tool?: LtiTool | null
  busy?: boolean
  error?: string
}>()

const emit = defineEmits<{
  save: [payload: LtiToolDraft]
  cancel: []
}>()

const title = ref('')
const clientId = ref('')
const loginUri = ref('')
const redirectUri = ref('')
const targetUri = ref('')
const active = ref(false)

watch(
  () => props.tool,
  (current) => {
    title.value = current?.title ?? ''
    clientId.value = current?.client_id ?? ''
    loginUri.value = current?.login_uri ?? ''
    redirectUri.value = current?.redirect_uri ?? ''
    targetUri.value = current?.target_uri ?? ''
    active.value = current?.active ?? false
  },
  { immediate: true },
)

function submit() {
  if (props.busy) return
  emit('save', {
    title: title.value.trim(),
    client_id: clientId.value.trim(),
    login_uri: loginUri.value.trim(),
    redirect_uri: redirectUri.value.trim(),
    target_uri: targetUri.value.trim(),
    active: active.value,
  })
}
</script>

<template>
  <Card class="space-y-4">
    <form class="space-y-4" @submit.prevent="submit">
      <fieldset :disabled="busy" class="space-y-3">
        <legend class="text-sm font-semibold">
          {{ tool ? 'Registrierung bearbeiten' : 'Lernwerkzeug registrieren' }}
        </legend>
        <FieldLabel label="Name des Lernwerkzeugs">
          <Input v-model="title" name="title" type="text" required />
        </FieldLabel>
        <FieldLabel label="LTI-Client-ID">
          <Input
            v-model="clientId"
            name="client_id"
            type="text"
            required
            :readonly="Boolean(tool)"
          />
        </FieldLabel>
        <FieldLabel label="Anmelde-URL des Werkzeugs">
          <Input v-model="loginUri" name="login_uri" type="url" required />
        </FieldLabel>
        <FieldLabel label="Registrierte Rückgabe-URL">
          <Input v-model="redirectUri" name="redirect_uri" type="url" required />
        </FieldLabel>
        <FieldLabel label="Ziel-URL des Kurslinks">
          <Input v-model="targetUri" name="target_uri" type="url" required />
        </FieldLabel>
        <Checkbox v-model="active" :disabled="busy">Für diesen Kurs freigeben</Checkbox>
        <div class="flex flex-wrap items-center gap-2 pt-1">
          <Button type="submit" :disabled="busy">Registrierung speichern</Button>
          <Button type="button" variant="secondary" :disabled="busy" @click="emit('cancel')">
            Abbrechen
          </Button>
        </div>
      </fieldset>
      <StatusNotice v-if="error" tone="destructive">{{ error }}</StatusNotice>
    </form>
  </Card>
</template>
