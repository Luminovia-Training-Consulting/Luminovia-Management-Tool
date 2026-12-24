<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import type { Review, Certificate } from '~/lib/profile-evidence'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'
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
const optionItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...props.options.map((file) =>
    selectItem(
      `${file.name} · Version ${file.version}`,
      file.version_id,
      file.version_id === props.review?.evidence?.version_id,
    ),
  ),
])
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
      <UAlert color="error" variant="subtle" role="alert" class="w-full" :description="error" />
      <UButton
        color="neutral"
        variant="outline"
        size="sm"
        class="rounded-full"
        :disabled="busy"
        @click="$emit('retry')"
        >Neu laden</UButton
      >
    </div>
    <UAlert v-if="notice" color="info" variant="subtle" role="status" :description="notice" />
    <template v-if="review">
      <template v-if="review.evidence">
        <p class="wrap-anywhere">Freigegeben <strong>{{ review.evidence.name }}</strong></p>
        <p class="text-xs text-muted-foreground">
          Das Zurückziehen beendet den Zugriff auf den Beleg. Bestätigungen und angenommene Aufträge bleiben
          bestehen.
        </p>
        <UButton
          class="justify-self-start rounded-full"
          color="neutral"
          variant="outline"
          size="sm"
          :disabled="busy"
          @click="$emit('save', null)"
          >Freigabe zurückziehen</UButton
        >
      </template>
      <p v-else class="text-muted-foreground">Kein Nachweis freigegeben.</p>
      <template v-if="!archived">
        <label v-if="options.length" class="grid min-w-0 gap-1 text-sm font-medium">
          Zertifikatsversion
          <USelect
            :model-value="toSelectValue(version)"
            :items="optionItems"
            value-key="value"
            label-key="label"
            class="w-full min-w-0"
            :disabled="busy"
            @update:model-value="version = fromSelectValue($event)"
          />
        </label>
        <p v-else-if="!busy && !error" class="text-muted-foreground">
          Lade zuerst einen Qualifikationsnachweis hoch.
        </p>
        <InfiniteSentinel v-if="more && !busy && !error" @visible="$emit('load')" />
        <template v-if="selected">
          <p class="wrap-anywhere tabular-nums">{{ selected.name }} · Version {{ selected.version }}</p>
          <code class="wrap-anywhere text-xs">SHA-256 {{ selected.sha256 }}</code>
          <UCheckbox
            :model-value="consent"
            :disabled="busy"
            label="Ich gebe diese Version für die Prüfung durch das berechtigte Management frei."
            class="whitespace-normal text-left"
            @update:model-value="consent = $event === true"
          />
          <UButton
            class="justify-self-start rounded-full"
            color="primary"
            variant="solid"
            :disabled="busy || !consent"
            @click="$emit('save', selected.version_id)"
            >Version freigeben</UButton
          >
        </template>
      </template>
      <UButton
        v-if="!review.verified && !removing"
        class="justify-self-start rounded-full"
        color="neutral"
        variant="ghost"
        size="sm"
        :disabled="busy"
        @click="removing = true"
        >Thema entfernen</UButton
      >
      <div v-else-if="!review.verified" class="flex flex-wrap gap-2">
        <p class="w-full">Dieses Thema einschließlich seiner Belegfreigabe aus deinem Profil entfernen?</p>
        <UButton
          size="sm"
          color="error"
          variant="solid"
          class="rounded-full"
          :disabled="busy"
          @click="$emit('remove')"
          >Entfernen</UButton
        >
        <UButton
          size="sm"
          color="neutral"
          variant="outline"
          class="rounded-full"
          :disabled="busy"
          @click="removing = false"
          >Abbrechen</UButton
        >
      </div>
    </template>
  </div>
</template>
