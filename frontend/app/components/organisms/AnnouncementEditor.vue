<script setup lang="ts">
import { ref, computed } from 'vue'
import {
  formDefaults,
  audienceLabels,
  audienceRoles,
  displayRange,
  visible,
  type AdminAnnouncement,
  type NoticeChange,
} from '~/lib/announcements'
const props = defineProps<{ source?: AdminAnnouncement; busy: boolean; action: NoticeChange['action'] }>()
const emit = defineEmits<{ submit: [change: NoticeChange] }>()
const fields = ref(formDefaults(props.source?.draft))
const confirmed = ref(false)
const legacy = computed(() => props.source?.draft.audience_roles.includes('owner'))
function toggle(role: (typeof audienceRoles)[number]) {
  const roles = fields.value.audience_roles
  fields.value.audience_roles = roles.includes(role) ? roles.filter((r) => r !== role) : [...roles, role]
  confirmed.value = false
}
</script>
<template>
  <form
    v-if="action === 'save'"
    @submit.prevent="emit('submit', { action: 'save', values: fields, confirmed })"
  >
    <fieldset :disabled="busy" class="grid min-w-0 gap-4">
      <div v-for="lang in ['de', 'en'] as const" :key="lang" :lang="lang" class="grid gap-3">
        <label
          >Titel ({{ lang.toUpperCase() }})<UInput v-model="fields[`title_${lang}`]" maxlength="200" required
        /></label>
        <label
          >Inhalt ({{ lang.toUpperCase() }})<UTextarea
            v-model="fields[`body_${lang}`]"
            maxlength="8000"
            required
        /></label>
      </div>
      <label>Beginn<UInput v-model="fields.starts_at" type="datetime-local" required /></label>
      <label>Ende<UInput v-model="fields.ends_at" type="datetime-local" required /></label>
      <label>Zeitzone<UInput v-model="fields.time_zone" required placeholder="Europe/Berlin" /></label>
      <p class="text-sm text-muted">Geplante Entwürfe müssen nach Beginn manuell veröffentlicht werden.</p>
      <fieldset class="space-y-2">
        <legend class="font-medium">Zielgruppe</legend>
        <p v-if="!fields.audience_roles.length" class="text-sm">Alle aktiven Konten</p>
        <div class="flex flex-wrap gap-2">
          <UButton
            v-for="role in audienceRoles"
            :key="role"
            type="button"
            :color="fields.audience_roles.includes(role) ? 'primary' : 'neutral'"
            :variant="fields.audience_roles.includes(role) ? 'solid' : 'outline'"
            :aria-pressed="fields.audience_roles.includes(role)"
            @click="toggle(role)"
            >{{ audienceLabels[role] }}</UButton
          >
        </div>
        <template v-if="legacy"
          ><p>Die frühere Eigentümerrolle entfällt. Bitte die neue Zielgruppe prüfen.</p>
          <UButton
            type="button"
            color="neutral"
            variant="outline"
            :aria-pressed="confirmed"
            @click="confirmed = !confirmed"
            >{{ confirmed ? 'Zielgruppe bestätigt' : 'Zielgruppe bestätigen' }}</UButton
          ></template
        >
      </fieldset>
      <UButton
        type="button"
        :color="fields.important ? 'primary' : 'neutral'"
        :variant="fields.important ? 'solid' : 'outline'"
        :aria-pressed="fields.important"
        @click="fields.important = !fields.important"
        >{{ fields.important ? 'Als wichtig markiert' : 'Als wichtig markieren' }}</UButton
      >
      <UButton type="submit" color="primary" variant="solid" :disabled="busy || (legacy && !confirmed)"
        >Entwurf speichern</UButton
      >
    </fieldset>
  </form>
  <div v-else-if="source" class="space-y-4 [overflow-wrap:anywhere]">
    <p class="text-sm text-muted">Version {{ source.version }} · {{ displayRange(source.draft) }}</p>
    <strong v-if="source.draft.important" class="text-primary">Wichtig</strong>
    <h3 class="font-semibold">{{ source.draft.title_de }}</h3>
    <p class="whitespace-pre-wrap">{{ source.draft.body_de }}</p>
    <h3 lang="en" class="font-semibold">{{ source.draft.title_en }}</h3>
    <p lang="en" class="whitespace-pre-wrap">{{ source.draft.body_en }}</p>
    <p>
      Zielgruppe ·
      {{
        source.draft.audience_roles.map((role) => audienceLabels[role]).join(', ') || 'Alle aktiven Konten'
      }}
    </p>
    <template v-if="action === 'publish'">
      <p v-if="legacy">Die frühere Eigentümerrolle vor dem Veröffentlichen entfernen.</p>
      <p v-else-if="!visible(source.draft)">
        Veröffentlichung nur im angegebenen Zeitraum möglich. Bitte dann erneut öffnen.
      </p>
      <UButton
        v-else
        color="primary"
        variant="solid"
        :disabled="busy"
        @click="emit('submit', { action: 'publish' })"
        >Jetzt veröffentlichen</UButton
      >
    </template>
    <template v-else-if="action === 'archive'"
      ><p>Die Ankündigung wird für alle ausgeblendet.</p>
      <UButton color="error" variant="solid" :disabled="busy" @click="emit('submit', { action: 'archive' })"
        >Archivierung bestätigen</UButton
      ></template
    >
    <template v-else
      ><p>Die zuletzt veröffentlichte Ausgabe kann wieder sichtbar werden.</p>
      <UButton color="primary" variant="solid" :disabled="busy" @click="emit('submit', { action: 'recover' })"
        >Wiederherstellung bestätigen</UButton
      ></template
    >
  </div>
</template>
