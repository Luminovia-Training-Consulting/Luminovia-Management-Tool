<script setup lang="ts">
defineProps<{
  isRealLecturer: boolean
  hasQualificationRole: boolean
  showPreferences: boolean
  isOperational: boolean
  passportLabel: string
  historyLabel: string
  availabilityLabel: string
  settingsLabel: string
  filesLabel: string
}>()

const emit = defineEmits<{
  openPassport: []
  openHistory: []
}>()
</script>

<template>
  <UButton
    v-if="isRealLecturer"
    color="neutral"
    variant="outline"
    icon="i-lucide-file-json"
    class="rounded-full"
    @click="emit('openPassport')"
  >
    {{ passportLabel }}
  </UButton>
  <UButton
    v-if="hasQualificationRole"
    color="neutral"
    variant="outline"
    icon="i-lucide-history"
    class="rounded-full"
    @click="emit('openHistory')"
  >
    {{ historyLabel }}
  </UButton>
  <UButton
    v-if="showPreferences"
    to="/calendar"
    color="neutral"
    variant="outline"
    icon="i-lucide-calendar-days"
    class="rounded-full"
  >
    {{ availabilityLabel }}
  </UButton>
  <UButton
    to="/settings"
    color="primary"
    variant="soft"
    icon="i-lucide-sliders-horizontal"
    class="rounded-full"
  >
    {{ settingsLabel }}
  </UButton>
  <UButton
    v-if="isOperational"
    to="/files"
    color="neutral"
    variant="outline"
    icon="i-lucide-folder-open"
    class="rounded-full"
  >
    {{ filesLabel }}
  </UButton>
</template>
