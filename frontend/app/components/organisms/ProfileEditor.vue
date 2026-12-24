<script setup lang="ts">
import { computed, onScopeDispose, ref, watch } from 'vue'
import { Check, Copy, Save } from 'lucide-vue-next'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Input from '~/components/ui/Input.vue'
import Textarea from '~/components/ui/Textarea.vue'
import Select from '~/components/ui/Select.vue'
import { editableProfile, profilePatch, type Profile, type ProfileFields } from '~/lib/profile'

const props = defineProps<{ profile: Profile; busy: boolean; notice: string; error: string }>()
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
const dirty = computed(() => Object.keys(profilePatch(props.profile, fields.value)).length > 0)
const zones = computed(() =>
  Array.from(new Set([props.profile.time_zone, 'UTC', ...Intl.supportedValuesOf('timeZone')])).filter(
    (value): value is string => !!value,
  ),
)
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
      <p
        v-if="profile.luminovia_user_id"
        class="flex flex-wrap items-center gap-1.5 text-sm text-muted-foreground"
      >
        <span
          >Benutzer-ID <code>{{ profile.luminovia_user_id }}</code></span
        >
        <Button
          type="button"
          variant="ghost"
          size="icon"
          class="size-7 rounded-full"
          aria-label="Benutzer-ID kopieren"
          @click="copyUserId"
        >
          <Check v-if="copiedId" class="size-3.5" aria-hidden="true" />
          <Copy v-else class="size-3.5" aria-hidden="true" />
        </Button>
      </p>
    </header>
    <div class="space-y-2">
      <label class="text-sm font-medium" for="display-name">Anzeigename</label>
      <Input
        id="display-name"
        v-model="fields.name"
        autocomplete="name"
        required
        maxlength="120"
        :disabled="busy"
      />
    </div>
    <div class="space-y-2">
      <label class="text-sm font-medium" for="biography">Über mich</label>
      <Textarea
        id="biography"
        v-model="fields.biography"
        maxlength="4000"
        rows="6"
        :disabled="busy"
        aria-describedby="bio-count"
      />
      <p id="bio-count" class="text-right text-xs text-muted-foreground">
        {{ fields.biography.length }} / 4000
      </p>
    </div>
    <div class="grid gap-4 sm:grid-cols-2">
      <div class="space-y-2">
        <label class="text-sm font-medium" for="phone">Telefon</label>
        <Input
          id="phone"
          v-model="fields.phone"
          type="tel"
          autocomplete="tel"
          maxlength="50"
          :disabled="busy"
        />
      </div>
      <div class="min-w-0 space-y-2">
        <label class="text-sm font-medium" for="zone">Zeitzone</label>
        <Select id="zone" v-model="fields.zone" :disabled="busy" required>
          <option v-for="zone in zones" :key="zone" :value="zone">{{ zone }}</option>
        </Select>
      </div>
    </div>
    <Alert v-if="notice" tone="success">{{ notice }}</Alert>
    <Alert v-if="error" tone="destructive">{{ error }}</Alert>
    <div class="flex flex-wrap gap-3">
      <Button type="submit" :disabled="busy || !dirty || !fields.name.trim()">
        <Save aria-hidden="true" />{{ busy ? 'Wird gespeichert …' : 'Profil speichern' }}
      </Button>
      <Button v-if="dirty || error" type="button" variant="outline" :disabled="busy" @click="emit('reload')"
        >Änderungen verwerfen und neu laden</Button
      >
    </div>
  </form>
</template>
