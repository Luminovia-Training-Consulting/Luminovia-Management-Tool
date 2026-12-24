<script setup lang="ts">
import FieldLabel from '~/components/atoms/FieldLabel.vue'
import { portalCardClass } from '~/lib/tones'

defineProps<{
  id: string
  canManage: boolean
  canEditCompanyAccess: boolean
  canEditDirectMeetingUrl: boolean
  showCompanyDeliveryLink: boolean
  accessTaskExists: boolean
  companyPlatform: boolean
  meetingUrl: string
  directMeetingUrl: string
  accessBusy: boolean
  accessNotice: string
  accessError: string
  busy: boolean
  hasWarning: boolean
}>()

const emit = defineEmits<{
  'update:companyPlatform': [value: boolean]
  'update:meetingUrl': [value: string]
  'update:directMeetingUrl': [value: string]
  savePlatformAccess: []
  saveDirectMeetingUrl: []
  createAccessTask: []
}>()
</script>

<template>
  <UCard
    v-if="
      canEditCompanyAccess ||
      canEditDirectMeetingUrl ||
      showCompanyDeliveryLink ||
      (canManage && !accessTaskExists)
    "
    :class="portalCardClass({ accent: 'mint' })"
    :ui="{ body: 'grid gap-3' }"
  >
    <div class="space-y-1">
      <slot name="heading" />
      <p class="text-xs text-muted-foreground">
        Markiere, ob die Lehrkraft bereits Zugang zur Firmenplattform bzw. zu benötigten Konten (z. B. MS
        Teams, Kundenportal) hat, oder hinterlege den Kurslink.
      </p>
    </div>
    <template v-if="canEditCompanyAccess">
      <UCheckbox
        :model-value="companyPlatform"
        :disabled="accessBusy"
        label="Zugang über Firmenplattform / eigenes Portal (z. B. MS Teams, Kundenkonto — Dozent hat Zugang)"
        @update:model-value="emit('update:companyPlatform', $event === true)"
      />
      <FieldLabel v-if="!companyPlatform" label="Meeting- oder Kurslink (HTTPS)">
        <UInput
          :model-value="meetingUrl"
          type="url"
          :maxlength="2000"
          placeholder="https://..."
          :disabled="accessBusy"
          class="w-full"
          @update:model-value="emit('update:meetingUrl', String($event ?? ''))"
        />
      </FieldLabel>
      <UAlert v-if="accessError" color="error" variant="subtle" role="alert" :description="accessError" />
      <UAlert
        v-if="accessNotice"
        color="success"
        variant="subtle"
        role="status"
        :description="accessNotice"
      />
      <UButton
        color="primary"
        variant="solid"
        class="justify-self-start rounded-full"
        :disabled="accessBusy"
        @click="emit('savePlatformAccess')"
      >
        {{ accessBusy ? 'Wird gespeichert …' : 'Zugang speichern' }}
      </UButton>
    </template>
    <template v-else-if="canEditDirectMeetingUrl">
      <FieldLabel label="Abweichender Meeting- oder Kurslink (HTTPS)">
        <UInput
          :model-value="directMeetingUrl"
          type="url"
          :maxlength="2000"
          placeholder="https://..."
          :disabled="busy || hasWarning"
          class="w-full"
          @update:model-value="emit('update:directMeetingUrl', String($event ?? ''))"
        />
      </FieldLabel>
      <UAlert v-if="accessError" color="error" variant="subtle" role="alert" :description="accessError" />
      <UButton
        color="primary"
        variant="solid"
        class="justify-self-start rounded-full"
        :disabled="busy || hasWarning"
        @click="emit('saveDirectMeetingUrl')"
      >
        Meeting-Link speichern
      </UButton>
    </template>
    <UButton
      v-if="showCompanyDeliveryLink"
      :to="{ path: '/courses', query: { run: id, view: 'course', section: 'delivery' } }"
      color="neutral"
      variant="outline"
      size="sm"
      icon="i-lucide-external-link"
      class="min-h-9 justify-self-start rounded-full"
    >
      Ort &amp; Zugang einrichten
    </UButton>
    <UButton
      v-if="canManage && !accessTaskExists"
      color="warning"
      variant="outline"
      class="justify-self-start rounded-full border-calendar-peach/55 bg-calendar-peach/10 text-calendar-peach hover:border-calendar-peach hover:bg-calendar-peach/20"
      :disabled="busy || hasWarning"
      @click="emit('createAccessTask')"
    >
      Aufgabe anlegen: Dozenten-Zugang (Teams / Portal)
    </UButton>
  </UCard>
</template>
