<script setup lang="ts">
import { computed, onScopeDispose, ref, watch } from 'vue'
import { editableProfile, profilePatch, type Profile, type ProfileFields } from '~/lib/profile'
import { selectItem } from '~/lib/select-items'

const props = withDefaults(
  defineProps<{
    profile: Profile
    busy: boolean
    notice: string
    error: string
    nameOnly?: boolean
  }>(),
  { nameOnly: false },
)
const emit = defineEmits<{ save: [fields: ProfileFields]; reload: []; edit: [] }>()
const fields = ref(editableProfile(props.profile))
const copiedId = ref(false)
let copiedTimer: ReturnType<typeof setTimeout> | undefined
onScopeDispose(() => clearTimeout(copiedTimer))
async function copyUserId() {
  if (!props.profile.luminovia_user_id) return
  try {
    await navigator.clipboard.writeText(props.profile.luminovia_user_id)
    copiedId.value = true
    clearTimeout(copiedTimer)
    copiedTimer = setTimeout(() => {
      copiedId.value = false
    }, 1800)
  } catch {
    copiedId.value = false
  }
}
watch(
  () => props.profile,
  (profile) => {
    fields.value = editableProfile(profile)
  },
)
const dirty = computed(() =>
  props.nameOnly
    ? fields.value.name.trim() !== props.profile.display_name
    : Object.keys(profilePatch(props.profile, fields.value)).length > 0,
)
const zones = computed(() =>
  Array.from(new Set([props.profile.time_zone, 'UTC', ...Intl.supportedValuesOf('timeZone')])).filter(
    (value): value is string => !!value,
  ),
)
const zoneItems = computed(() => zones.value.map((zone) => selectItem(zone, zone)))
</script>

<template>
  <form
    class="grid gap-5"
    :aria-busy="busy"
    @submit.prevent="emit('save', { ...fields })"
    @input="emit('edit')"
  >
    <header>
      <h2 class="text-lg font-semibold">Mein Profil</h2>
      <p v-if="profile.luminovia_user_id" class="flex flex-wrap items-center gap-1.5 text-sm text-muted">
        <span>Benutzer-ID <code>{{ profile.luminovia_user_id }}</code></span>
        <UButton
          type="button"
          color="neutral"
          variant="ghost"
          size="sm"
          square
          class="min-h-0 size-7 rounded-full"
          :icon="copiedId ? 'i-lucide-check' : 'i-lucide-copy'"
          aria-label="Benutzer-ID kopieren"
          @click="copyUserId"
        />
      </p>
    </header>
    <div class="space-y-2">
      <label class="text-sm font-medium" for="display-name">Anzeigename</label>
      <UInput
        id="display-name"
        :model-value="fields.name"
        autocomplete="name"
        required
        :maxlength="120"
        :disabled="busy"
        class="w-full"
        @update:model-value="fields.name = String($event ?? '')"
      />
    </div>
    <template v-if="!nameOnly">
      <div class="space-y-2">
        <label class="text-sm font-medium" for="biography">Über mich</label>
        <UTextarea
          id="biography"
          :model-value="fields.biography"
          :maxlength="4000"
          :rows="6"
          :disabled="busy"
          aria-describedby="bio-count"
          class="w-full"
          @update:model-value="fields.biography = String($event ?? '')"
        />
        <p id="bio-count" class="text-right text-xs text-muted">{{ fields.biography.length }} / 4000</p>
      </div>
      <div class="grid gap-4 sm:grid-cols-2">
        <div class="space-y-2">
          <label class="text-sm font-medium" for="phone">Telefon</label>
          <UInput
            id="phone"
            :model-value="fields.phone"
            type="tel"
            autocomplete="tel"
            :maxlength="50"
            :disabled="busy"
            class="w-full"
            @update:model-value="fields.phone = String($event ?? '')"
          />
        </div>
        <div class="min-w-0 space-y-2">
          <label class="text-sm font-medium" for="zone">Zeitzone</label>
          <USelect
            id="zone"
            :model-value="fields.zone"
            :items="zoneItems"
            value-key="value"
            label-key="label"
            :disabled="busy"
            required
            class="w-full"
            @update:model-value="fields.zone = String($event ?? '')"
          />
        </div>
      </div>
    </template>
    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="error" color="error" variant="subtle" role="alert" :description="error" />
    <div class="flex flex-wrap gap-3">
      <UButton
        type="submit"
        color="primary"
        variant="solid"
        icon="i-lucide-save"
        :disabled="busy || !dirty || !fields.name.trim()"
      >
        {{ busy ? 'Wird gespeichert …' : 'Profil speichern' }}
      </UButton>
      <UButton
        v-if="dirty || error"
        type="button"
        color="neutral"
        variant="outline"
        :disabled="busy"
        @click="emit('reload')"
        >Änderungen verwerfen und neu laden</UButton
      >
    </div>
  </form>
</template>
