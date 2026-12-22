<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Select from '~/components/ui/Select.vue'
import type { Review, Certificate } from '~/lib/profile-evidence'
const props = defineProps<{
  review?: Review
  options: Certificate[]
  busy: boolean
  error: string
  notice: string
  more: boolean
  archived: boolean
}>()
defineEmits<{ save: [version: string | null]; load: []; retry: []; remove: [] }>()
const removing = ref(false)
const version = ref('')
const selected = computed(() => props.options.find((file) => file.version_id === version.value))
const consent = ref(false)
watch(version, () => {
  consent.value = false
})
watch(
  () => props.review,
  () => {
    version.value = ''
    consent.value = false
  },
)
</script>
<template>
  <div
    class="grid min-w-0 gap-3 rounded-xl border border-hairline bg-surface-muted/50 p-4 text-sm"
    :aria-busy="busy"
  >
    <p v-if="busy" role="status" class="text-muted-foreground">Bitte warten …</p>
    <div v-if="error" class="grid justify-items-start gap-2">
      <Alert tone="destructive" class="w-full">{{ error }}</Alert>
      <Button variant="outline" size="sm" shape="pill" :disabled="busy" @click="$emit('retry')"
        >Neu laden</Button
      >
    </div>
    <Alert v-if="notice" tone="info">{{ notice }}</Alert>
    <template v-if="review">
      <template v-if="review.evidence">
        <p class="wrap-anywhere">
          Freigegeben <strong>{{ review.evidence.name }}</strong>
        </p>
        <p class="text-xs text-muted-foreground">
          Das Zurückziehen beendet den Zugriff auf den Beleg. Bestätigungen und angenommene Aufträge bleiben
          bestehen.
        </p>
        <Button
          class="justify-self-start"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="$emit('save', null)"
          >Freigabe zurückziehen</Button
        >
      </template>
      <p v-else class="text-muted-foreground">Kein Nachweis freigegeben.</p>
      <template v-if="!archived">
        <label v-if="options.length" class="grid min-w-0 gap-1 text-sm font-medium">
          Zertifikatsversion
          <Select v-model="version" class="min-w-0" :disabled="busy">
            <option value="">Bitte auswählen</option>
            <option
              v-for="file in options"
              :key="file.version_id"
              :value="file.version_id"
              :disabled="file.version_id === review.evidence?.version_id"
            >
              {{ file.name }} · Version {{ file.version }}
            </option>
          </Select>
        </label>
        <p v-else-if="!busy && !error" class="text-muted-foreground">
          Lade zuerst einen Qualifikationsnachweis hoch.
        </p>
        <Button
          v-if="more"
          class="justify-self-start"
          variant="outline"
          size="sm"
          shape="pill"
          :disabled="busy"
          @click="$emit('load')"
          >Weitere Zertifikate</Button
        >
        <template v-if="selected">
          <p class="wrap-anywhere tabular-nums">{{ selected.name }} · Version {{ selected.version }}</p>
          <code class="wrap-anywhere text-xs">SHA-256 {{ selected.sha256 }}</code>
          <Button
            variant="outline"
            shape="pill"
            class="whitespace-normal text-left"
            role="checkbox"
            :aria-checked="consent"
            :disabled="busy"
            @click="consent = !consent"
          >
            <span class="size-5 shrink-0 rounded border border-hairline" aria-hidden="true">{{
              consent ? '✓' : ''
            }}</span>
            Ich gebe diese Version für die Prüfung durch das berechtigte Management frei.
          </Button>
          <Button
            class="justify-self-start"
            shape="pill"
            :disabled="busy || !consent"
            @click="$emit('save', selected.version_id)"
            >Version freigeben</Button
          >
        </template>
      </template>
      <Button
        v-if="!review.verified && !removing"
        class="justify-self-start"
        variant="ghost"
        size="sm"
        shape="pill"
        :disabled="busy"
        @click="removing = true"
        >Thema entfernen</Button
      >
      <div v-else-if="!review.verified" class="flex flex-wrap gap-2">
        <p class="w-full">Dieses Thema einschließlich seiner Belegfreigabe aus deinem Profil entfernen?</p>
        <Button size="sm" shape="pill" variant="destructive" :disabled="busy" @click="$emit('remove')"
          >Entfernen</Button
        >
        <Button size="sm" shape="pill" variant="outline" :disabled="busy" @click="removing = false"
          >Abbrechen</Button
        >
      </div>
    </template>
  </div>
</template>
