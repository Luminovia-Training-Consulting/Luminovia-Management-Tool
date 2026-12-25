<script setup lang="ts">
import { ref } from 'vue'
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import type { LtiDynamicRegistrationDraft } from '~/lib/lti'

const props = defineProps<{
  pending: boolean
  redirect: string
  error: string
}>()

const emit = defineEmits<{
  register: [draft: LtiDynamicRegistrationDraft]
  reset: []
  refresh: []
}>()

const initiation = ref('')
const jwks = ref('')
const key = ref('')
const roster = ref(false)
const grades = ref(false)

function submit() {
  if (props.pending) return
  emit('register', {
    initiation: initiation.value,
    jwks: jwks.value,
    key: key.value,
    roster: roster.value,
    grades: grades.value,
  })
}

function reloadList() {
  emit('reset')
  emit('refresh')
}
</script>

<template>
  <PortalDisclosure label="Dynamische Tool-Registrierung (LTI 1.3)">
    <div class="grid min-w-0 gap-3 text-sm">
      <form class="grid min-w-0 gap-3" @submit.prevent="submit">
        <fieldset :disabled="pending" class="grid min-w-0 gap-3">
          <UFormField label="Registrierungs-URL des Anbieters (HTTPS)" required>
            <UInput
              v-model="initiation"
              name="initiation"
              type="url"
              required
              maxlength="1500"
              placeholder="https://tool.example/lti/register"
              class="w-full"
            />
          </UFormField>
          <UFormField label="JWKS-URL des Anbieters (gleiche Origin, HTTPS)" required>
            <UInput
              v-model="jwks"
              name="jwks"
              type="url"
              required
              maxlength="1500"
              placeholder="https://tool.example/.well-known/jwks.json"
              class="w-full"
            />
          </UFormField>
          <UFormField label="Öffentlicher RSA-JWK (JSON)" required>
            <UTextarea
              v-model="key"
              name="key"
              :rows="4"
              required
              maxlength="4096"
              spellcheck="false"
              placeholder='{"kty":"RSA","kid":"key-1","n":"...","e":"AQAB"}'
              class="w-full font-mono text-xs"
            />
          </UFormField>
          <UCheckbox
            :model-value="roster"
            label="Mitgliederliste (NRPS) freigeben"
            @update:model-value="roster = $event === true"
          />
          <UCheckbox
            :model-value="grades"
            label="Notensynchronisation (AGS) freigeben"
            @update:model-value="grades = $event === true"
          />
          <div>
            <UButton
              type="submit"
              color="primary"
              variant="solid"
              size="sm"
              class="rounded-full"
              :loading="pending"
            >
              Registrierung vorbereiten
            </UButton>
          </div>
        </fieldset>
      </form>

      <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />

      <div v-if="redirect" class="grid gap-3 rounded-xl border border-default bg-elevated/40 p-3">
        <p class="text-xs text-muted">
          Prüfe die Freigabe beim Anbieter im neuen Tab und lade anschließend die Werkzeugliste neu.
        </p>
        <div class="flex flex-wrap items-center gap-2">
          <UButton
            :href="redirect"
            target="_blank"
            rel="noopener noreferrer"
            color="primary"
            variant="soft"
            size="sm"
            trailing-icon="i-lucide-external-link"
            class="rounded-full"
          >
            Anbieter-Registrierung öffnen
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-refresh-cw"
            class="rounded-full"
            @click="reloadList"
          >
            Konfigurationen neu laden
          </UButton>
        </div>
      </div>
    </div>
  </PortalDisclosure>
</template>
