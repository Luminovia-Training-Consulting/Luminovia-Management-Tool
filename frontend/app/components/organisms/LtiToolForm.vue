<script setup lang="ts">
import { ref, watch } from 'vue'
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import type { LtiTool, LtiToolDraft } from '~/lib/lti'
import { portalCardClass } from '~/lib/tones'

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
  <UCard :class="[portalCardClass({ accent: 'lilac' }), 'rounded-2xl']" :ui="{ body: 'space-y-4' }">
    <form class="space-y-4" @submit.prevent="submit">
      <fieldset :disabled="busy" class="space-y-3">
        <legend class="font-display text-sm font-semibold">
          {{ tool ? 'Registrierung bearbeiten' : 'Lernwerkzeug registrieren' }}
        </legend>
        <FieldLabel label="Name des Lernwerkzeugs">
          <UInput
            :model-value="title"
            name="title"
            type="text"
            required
            class="w-full"
            @update:model-value="title = String($event ?? '')"
          />
        </FieldLabel>
        <FieldLabel label="LTI-Client-ID">
          <UInput
            :model-value="clientId"
            name="client_id"
            type="text"
            required
            :readonly="Boolean(tool)"
            class="w-full"
            @update:model-value="clientId = String($event ?? '')"
          />
        </FieldLabel>
        <FieldLabel label="Anmelde-URL des Werkzeugs">
          <UInput
            :model-value="loginUri"
            name="login_uri"
            type="url"
            required
            class="w-full"
            @update:model-value="loginUri = String($event ?? '')"
          />
        </FieldLabel>
        <FieldLabel label="Registrierte Rückgabe-URL">
          <UInput
            :model-value="redirectUri"
            name="redirect_uri"
            type="url"
            required
            class="w-full"
            @update:model-value="redirectUri = String($event ?? '')"
          />
        </FieldLabel>
        <FieldLabel label="Ziel-URL des Kurslinks">
          <UInput
            :model-value="targetUri"
            name="target_uri"
            type="url"
            required
            class="w-full"
            @update:model-value="targetUri = String($event ?? '')"
          />
        </FieldLabel>
        <UCheckbox
          :model-value="active"
          :disabled="busy"
          label="Für diesen Kurs freigeben"
          @update:model-value="active = $event === true"
        />
        <div class="flex flex-wrap items-center gap-2 pt-1">
          <UButton type="submit" color="primary" variant="solid" class="rounded-full" :disabled="busy">
            Registrierung speichern
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="soft"
            class="rounded-full"
            :disabled="busy"
            @click="emit('cancel')"
          >
            Abbrechen
          </UButton>
        </div>
      </fieldset>
      <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    </form>
  </UCard>
</template>
