<script setup lang="ts">
import { computed, ref } from 'vue'
import PortalToggleGroup, { type ToggleGroupChoice } from '~/components/atoms/PortalToggleGroup.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import type { Person } from '~/lib/people-directory'
import { roleNames, type AccountCompany } from '~/lib/people-management'
import { fromSelectValue, selectItem, toSelectValue } from '~/lib/select-items'

const fields = defineModel<{ name: string; email: string; role: string; organisation: string }>('fields', {
  required: true,
})
const newName = defineModel<string>('newName', { required: true })
const mode = defineModel<'invite' | 'create'>('mode', { default: 'invite' })
const password = defineModel<string>('password', { default: '' })

const props = defineProps<{
  person?: Person
  available: string[]
  selected: string[]
  needsCompany: boolean
  manageLinks: boolean
  creating: boolean
  canManageOrgs: boolean
  companyFailed: boolean
  companies?: AccountCompany[]
  linked: string[]
  disabled: boolean
  cancelDisabled?: boolean
}>()

const emit = defineEmits<{
  toggle: [role: string]
  retry: []
  confirmLink: [id: string, remove: boolean]
  regeneratePassword: []
  cancel: []
}>()

const showPassword = ref(false)
const copied = ref(false)

const modeItems: readonly ToggleGroupChoice[] = [
  { value: 'invite', label: 'Einladung per E-Mail' },
  { value: 'create', label: 'Direkt erstellen & Zugangsmail' },
]

const roleItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...props.available.map((role) => selectItem(roleNames[role] ?? role, role)),
])

const companyItems = computed(() => [
  selectItem('Bitte auswählen', ''),
  ...(!props.person && props.canManageOrgs ? [selectItem('Neues Unternehmen anlegen', 'new')] : []),
  ...(props.companies ?? [])
    .filter((item) => !props.linked.includes(item.id))
    .map((item) => selectItem(item.name, item.id)),
])

function onModeChange(value: unknown) {
  if (value === 'invite' || value === 'create') mode.value = value
}

async function copyPassword() {
  if (!password.value) return
  try {
    await navigator.clipboard.writeText(password.value)
    copied.value = true
    setTimeout(() => {
      copied.value = false
    }, 2000)
  } catch {
    copied.value = false
  }
}
</script>

<template>
  <div v-if="person" class="flex flex-wrap gap-2">
    <UButton
      v-for="role in available"
      :key="role"
      :color="selected.includes(role) ? 'primary' : 'neutral'"
      :variant="selected.includes(role) ? 'solid' : 'outline'"
      :aria-pressed="selected.includes(role)"
      @click="emit('toggle', role)"
      >{{ roleNames[role] }}</UButton
    >
    <p v-for="role in selected.filter((key) => !available.includes(key))" :key="role">
      {{ roleNames[role] }} (fest)
    </p>
  </div>
  <div v-else class="grid min-w-0 gap-3">
    <PortalToggleGroup
      :model-value="mode"
      :items="modeItems"
      label="Zugangsart wählen"
      class="w-full flex-wrap sm:w-auto [&>button]:h-auto [&>button]:whitespace-normal [&>button]:text-left"
      @update:model-value="onModeChange"
    />
    <div class="grid min-w-0 gap-3 md:grid-cols-3">
      <label class="grid min-w-0 gap-1 font-medium"
        >E-Mail-Adresse<UInput
          :model-value="fields.email"
          type="email"
          required
          :maxlength="254"
          class="w-full"
          @update:model-value="fields.email = String($event ?? '')"
      /></label>
      <label class="grid min-w-0 gap-1 font-medium"
        >Anzeigename<UInput
          :model-value="fields.name"
          :maxlength="120"
          :required="mode === 'create'"
          class="w-full"
          @update:model-value="fields.name = String($event ?? '')"
      /></label>
      <label class="grid min-w-0 gap-1 font-medium">
        Rolle
        <USelect
          :model-value="toSelectValue(fields.role)"
          :items="roleItems"
          value-key="value"
          label-key="label"
          required
          class="w-full"
          @update:model-value="fields.role = fromSelectValue($event)"
        />
      </label>
    </div>
    <div v-if="mode === 'create'" class="grid gap-1.5">
      <label class="grid gap-1 font-medium">
        Temporäres Startpasswort
        <div class="flex flex-wrap items-center gap-2">
          <UInput
            :model-value="password"
            :type="showPassword ? 'text' : 'password'"
            autocomplete="new-password"
            required
            :maxlength="128"
            class="min-w-44 flex-1 font-mono"
            @update:model-value="password = String($event ?? '')"
          />
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            square
            class="min-h-0 size-9 rounded-full"
            :icon="showPassword ? 'i-lucide-eye-off' : 'i-lucide-eye'"
            :aria-label="showPassword ? 'Passwort verbergen' : 'Passwort anzeigen'"
            :aria-pressed="showPassword"
            @click="showPassword = !showPassword"
          />
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            class="rounded-full"
            :icon="copied ? 'i-lucide-check' : 'i-lucide-copy'"
            :disabled="!password"
            @click="copyPassword"
          >
            {{ copied ? 'Kopiert' : 'Kopieren' }}
          </UButton>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            size="sm"
            icon="i-lucide-refresh-cw"
            class="rounded-full whitespace-nowrap"
            @click="emit('regeneratePassword')"
          >
            Neu erzeugen
          </UButton>
        </div>
      </label>
      <p class="text-xs text-muted-foreground">
        Mind. 8 Zeichen mit Groß-/Kleinbuchstaben, Ziffer und Sonderzeichen. Nach der Erstellung wird
        automatisch eine Zugangs-E-Mail zum Setzen des eigenen Passworts versendet.
      </p>
    </div>
  </div>
  <template v-if="needsCompany || manageLinks">
    <AsyncState v-if="companyFailed" state="unavailable" @retry="emit('retry')" />
    <AsyncState v-else-if="!companies" state="loading" />
    <template v-else>
      <div
        v-for="item in companies.filter((item) => linked.includes(item.id))"
        :key="item.id"
        class="flex flex-wrap items-center gap-2"
      >
        <span>{{ item.name }}</span>
        <UButton color="neutral" variant="outline" size="sm" @click="emit('confirmLink', item.id, true)"
          >Zuordnung aufheben</UButton
        >
      </div>
      <label class="grid min-w-0 gap-1 font-medium">
        Unternehmen
        <USelect
          :model-value="toSelectValue(fields.organisation)"
          :items="companyItems"
          value-key="value"
          label-key="label"
          class="w-full min-w-0"
          :required="needsCompany"
          @update:model-value="fields.organisation = fromSelectValue($event)"
        />
      </label>
      <label v-if="creating" class="grid gap-1 font-medium"
        >Name des Unternehmens<UInput
          :model-value="newName"
          required
          :maxlength="200"
          class="w-full"
          @update:model-value="newName = String($event ?? '')"
      /></label>
      <UButton
        v-if="manageLinks"
        class="justify-self-start"
        color="neutral"
        variant="outline"
        :disabled="!fields.organisation"
        @click="emit('confirmLink', fields.organisation, false)"
        >Unternehmen zuordnen</UButton
      >
    </template>
  </template>
  <div class="flex flex-wrap justify-end gap-2">
    <UButton
      type="button"
      color="neutral"
      variant="outline"
      class="rounded-full"
      :disabled="cancelDisabled"
      @click="emit('cancel')"
      >Abbrechen</UButton
    >
    <UButton type="submit" color="primary" variant="solid" class="rounded-full" :disabled="disabled">{{
      person ? 'Rollen prüfen' : mode === 'create' ? 'Konto prüfen' : 'Einladung prüfen'
    }}</UButton>
  </div>
</template>
