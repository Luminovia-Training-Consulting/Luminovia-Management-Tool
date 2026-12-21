<script setup lang="ts">
import { Download } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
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
    <Button variant="outline" class="justify-self-start" :disabled="downloading" @click="emit('download')"
      ><Download aria-hidden="true" />Freigegebenen Beleg laden</Button
    >
  </template>
  <p v-else>Kein Beleg freigegeben.</p>
  <p v-if="notice" role="status">{{ notice }}</p>
  <label v-if="decision !== 'revoke'"
    >Gültig bis (UTC, optional)<Input v-model="expiry" type="datetime-local" :disabled="!!decision"
  /></label>
  <div v-if="!decision" class="flex flex-wrap gap-2">
    <Button
      v-if="editable && !review.verified"
      size="sm"
      variant="outline"
      :disabled="downloading"
      @click="emit('removeTopic')"
      >Expertise entfernen</Button
    >
    <Button size="sm" variant="outline" @click="decision = 'attest'">Fachlich bestätigen</Button>
    <Button v-if="review.evidence" size="sm" variant="outline" @click="decision = 'evidence'"
      >Mit Beleg bestätigen</Button
    >
    <Button v-if="review.verified" size="sm" variant="outline" @click="decision = 'revoke'"
      >Bestätigung zurückziehen</Button
    >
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
    <Button size="sm" :disabled="saving" @click="emit('save')">Änderung bestätigen</Button>
    <Button size="sm" variant="outline" :disabled="saving" @click="decision = undefined">Abbrechen</Button>
  </div>
</template>
