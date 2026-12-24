<script setup lang="ts">
import type { Review } from '~/lib/profile-evidence'

const expiry = defineModel<string>('expiry', { required: true })
const decision = defineModel<'attest' | 'evidence' | 'revoke' | undefined>('decision')

defineProps<{
  review: Review
  editable: boolean
  downloading: boolean
  saving: boolean
  notice: string
}>()

const emit = defineEmits<{
  download: []
  removeTopic: []
  save: []
}>()
</script>

<template>
  <p>
    {{
      !review.verified
        ? 'Nicht bestätigt'
        : review.valid_until && Date.parse(review.valid_until) <= Date.now()
          ? 'Abgelaufen'
          : 'Bestätigt'
    }}
  </p>
  <template v-if="review.evidence">
    <p class="wrap-anywhere">{{ review.evidence.name }}</p>
    <UButton
      type="button"
      color="neutral"
      variant="outline"
      icon="i-lucide-download"
      class="justify-self-start"
      :disabled="downloading"
      @click="emit('download')"
    >
      Freigegebenen Beleg laden
    </UButton>
  </template>
  <p v-else>Kein Beleg freigegeben.</p>
  <p v-if="notice" role="status">{{ notice }}</p>
  <label v-if="decision !== 'revoke'" class="grid gap-1">
    Gültig bis (UTC, optional)
    <UInput
      :model-value="expiry"
      type="datetime-local"
      :disabled="!!decision"
      class="w-full"
      @update:model-value="expiry = String($event ?? '')"
    />
  </label>
  <div v-if="!decision" class="flex flex-wrap gap-2">
    <UButton
      v-if="editable && !review.verified"
      type="button"
      size="sm"
      color="neutral"
      variant="outline"
      :disabled="downloading"
      @click="emit('removeTopic')"
    >
      Expertise entfernen
    </UButton>
    <UButton type="button" size="sm" color="neutral" variant="outline" @click="decision = 'attest'">
      Fachlich bestätigen
    </UButton>
    <UButton
      v-if="review.evidence"
      type="button"
      size="sm"
      color="neutral"
      variant="outline"
      @click="decision = 'evidence'"
    >
      Mit Beleg bestätigen
    </UButton>
    <UButton
      v-if="review.verified"
      type="button"
      size="sm"
      color="neutral"
      variant="outline"
      @click="decision = 'revoke'"
    >
      Bestätigung zurückziehen
    </UButton>
  </div>
  <div v-else class="flex flex-wrap gap-2">
    <p class="w-full">
      {{
        decision === 'revoke'
          ? 'Bestätigung zurückziehen?'
          : decision === 'evidence'
            ? 'Diese Qualifikation anhand des Belegs bestätigen?'
            : 'Diese Qualifikation ohne Beleg bestätigen?'
      }}
    </p>
    <UButton type="button" size="sm" color="primary" variant="solid" :disabled="saving" @click="emit('save')">
      Änderung bestätigen
    </UButton>
    <UButton
      type="button"
      size="sm"
      color="neutral"
      variant="outline"
      :disabled="saving"
      @click="decision = undefined"
    >
      Abbrechen
    </UButton>
  </div>
</template>
