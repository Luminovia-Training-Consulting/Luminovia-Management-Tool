<script setup lang="ts">
import { computed, defineAsyncComponent, ref } from 'vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { useCourseEnrolments } from '~/composables/courses/useCourseEnrolments'
import {
  enrolmentStatusLabels,
  type CourseEnrolment,
  type EnrolmentCandidate,
  type EnrolmentStatus,
} from '~/lib/course-enrolments'
import type { CourseWorkspace, WorkspaceContext } from '~/lib/course-workspace'
import { portalCardClass } from '~/lib/tones'

const CourseEnrolmentAddPanel = defineAsyncComponent(
  () => import('~/components/organisms/CourseEnrolmentAddPanel.vue'),
)

const props = defineProps<{
  ctx: WorkspaceContext
  room: CourseWorkspace
  disabled?: boolean
}>()

const emit = defineEmits<{ reload: [] }>()

const {
  enrolments,
  candidates,
  loading,
  candidatesLoading,
  busy,
  exporting,
  inviting,
  error,
  notice,
  importError,
  importSummary,
  allowed,
  canInviteCompany,
  searchCandidates,
  changeStatus,
  exportParticipationCsv,
  exportRosterJson,
  importParticipantsFile,
  inviteCompanyParticipant,
  refresh,
} = useCourseEnrolments({
  ctx: computed(() => props.ctx),
  room: computed(() => props.room),
  disabled: computed(() => Boolean(props.disabled)),
})

const pendingChange = ref<{
  participant: Pick<CourseEnrolment, 'user_id' | 'display_name'>
  status: EnrolmentStatus
} | null>(null)

const confirmText = computed(() => {
  const change = pendingChange.value
  if (!change) return ''
  const name = change.participant.display_name
  if (change.status === 'enrolled') return `Möchtest du ${name} zu diesem Kurs anmelden?`
  if (change.status === 'completed') return `Möchtest du den Kurs für ${name} als abgeschlossen erfassen?`
  return `Möchtest du die Kursanmeldung von ${name} entfernen? Der aktuelle Kurszugang endet.`
})

const effectiveDisabled = computed(() => Boolean(props.disabled) || !props.room.writable)

function requestChange(
  participant: Pick<CourseEnrolment, 'user_id' | 'display_name'>,
  status: EnrolmentStatus,
) {
  pendingChange.value = { participant, status }
}

async function confirmChange() {
  const change = pendingChange.value
  if (!change) return
  const ok = await changeStatus(change.participant.user_id, change.status)
  pendingChange.value = null
  if (ok) emit('reload')
}

function onEnrolCandidate(candidate: EnrolmentCandidate) {
  requestChange(candidate, 'enrolled')
}

function badgeColor(status: EnrolmentStatus) {
  if (status === 'completed') return 'success'
  if (status === 'removed') return 'neutral'
  return 'primary'
}
</script>

<template>
  <UCard
    v-if="allowed"
    :class="portalCardClass({ accent: 'sky' })"
    :ui="{ body: 'grid min-w-0 gap-4 p-4 text-sm' }"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 class="font-display flex items-center gap-2 text-base font-semibold">
        <UIcon name="i-lucide-users" class="size-4 text-tone" aria-hidden="true" />
        Teilnehmende &amp; Einschreibungen
      </h3>
      <div class="flex flex-wrap gap-2">
        <UButton
          v-if="enrolments.length"
          color="neutral"
          variant="outline"
          size="xs"
          icon="i-lucide-file-spreadsheet"
          class="rounded-full"
          :loading="exporting"
          :disabled="busy || exporting"
          @click="exportParticipationCsv"
        >
          Teilnahmebericht (CSV)
        </UButton>
        <UButton
          v-if="enrolments.length"
          color="neutral"
          variant="outline"
          size="xs"
          icon="i-lucide-download"
          class="rounded-full"
          :loading="exporting"
          :disabled="busy || exporting"
          @click="exportRosterJson"
        >
          Belegung (JSON)
        </UButton>
        <UButton
          color="neutral"
          variant="ghost"
          size="xs"
          icon="i-lucide-refresh-cw"
          :disabled="loading || busy"
          @click="refresh"
        >
          Aktualisieren
        </UButton>
      </div>
    </div>

    <UAlert v-if="notice" color="success" variant="subtle" role="status" :description="notice" />
    <UAlert v-if="error" color="error" variant="soft" role="alert" :description="error" />

    <AsyncState v-if="loading && !enrolments.length" state="loading" variant="rows" :count="3" />
    <p v-else-if="!enrolments.length" class="text-muted">Dieser Kurs hat noch keine Anmeldungen.</p>
    <ul v-else class="grid gap-2">
      <li
        v-for="item in enrolments"
        :key="item.user_id"
        class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-hairline bg-surface-muted/35 p-3"
      >
        <div class="flex min-w-0 flex-wrap items-center gap-2">
          <span class="font-medium wrap-anywhere">{{ item.display_name }}</span>
          <UBadge :color="badgeColor(item.status)" variant="subtle">
            {{ enrolmentStatusLabels[item.status] }}
          </UBadge>
        </div>
        <div class="flex flex-wrap gap-2">
          <UButton
            v-if="room.ended && item.status === 'enrolled'"
            color="neutral"
            variant="outline"
            size="xs"
            icon="i-lucide-award"
            class="rounded-full"
            :disabled="busy || effectiveDisabled"
            @click="requestChange(item, 'completed')"
          >
            Abschluss erfassen
          </UButton>
          <UButton
            v-if="item.status !== 'removed'"
            color="error"
            variant="ghost"
            size="xs"
            icon="i-lucide-user-minus"
            class="rounded-full"
            :disabled="busy || effectiveDisabled"
            @click="requestChange(item, 'removed')"
          >
            Entfernen
          </UButton>
        </div>
      </li>
    </ul>

    <CourseEnrolmentAddPanel
      v-if="!effectiveDisabled"
      :academy="room.academy"
      :can-invite-company="canInviteCompany"
      :candidates="candidates"
      :candidates-loading="candidatesLoading"
      :busy="busy"
      :inviting="inviting"
      :disabled="effectiveDisabled"
      :import-error="importError"
      :import-summary="importSummary"
      @search="searchCandidates"
      @enrol="onEnrolCandidate"
      @import-file="(file) => importParticipantsFile(file)"
      @invite-company="inviteCompanyParticipant"
    />

    <UModal
      :open="Boolean(pendingChange)"
      title="Kursanmeldung verwalten"
      :description="confirmText"
      :dismissible="!busy"
      @update:open="(val) => !val && !busy && (pendingChange = null)"
    >
      <template #footer>
        <div class="flex w-full justify-end gap-2">
          <UButton color="neutral" variant="outline" :disabled="busy" @click="pendingChange = null">
            Zurück
          </UButton>
          <UButton color="primary" variant="solid" :loading="busy" @click="confirmChange">
            Bestätigen
          </UButton>
        </div>
      </template>
    </UModal>
  </UCard>
  <UAlert
    v-else
    color="warning"
    variant="subtle"
    description="Kein Zugriff auf die Verwaltung der Kursanmeldungen."
  />
</template>
