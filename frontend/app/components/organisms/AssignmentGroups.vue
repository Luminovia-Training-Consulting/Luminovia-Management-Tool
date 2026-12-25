<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import { computed, ref, watch } from 'vue'
import type { CourseAssignmentTeam } from '../../../shared/courses/course-assignment-schema'
import type { Task, Change } from '~/lib/course-assignments'
import type { CourseWorkspace } from '~/lib/course-workspace'
import AssignmentGroupCard from '~/components/molecules/AssignmentGroupCard.vue'
import AssignmentGroupForm from '~/components/molecules/AssignmentGroupForm.vue'
import AssignmentExtensionForm from '~/components/molecules/AssignmentExtensionForm.vue'
import AssignmentGroupRemoveDialog from '~/components/molecules/AssignmentGroupRemoveDialog.vue'
import { safeRandomUuid } from '~/lib/random-uuid'

type SaveTeamPayload = Extract<Change, { action: 'save_team' }>['payload']

const props = defineProps<{
  task: Task
  zone: string
  roster: NonNullable<CourseWorkspace['roster']>
  staff: boolean
  disabled: boolean
  actor?: string
}>()
const emit = defineEmits<{ change: [item: Change] }>()

const editing = ref('')
const confirmRemove = ref<CourseAssignmentTeam | null>(null)
const error = ref('')
const pendingSave = ref<{ teamId: string; previousVersion: number } | null>(null)

const current = computed(() => props.task.teams.find((t) => t.id === editing.value))
const personName = (userId: string) => props.roster.find((p) => p.user_id === userId)?.name ?? userId

watch(
  () => props.task.assignment_id,
  () => {
    editing.value = ''
    confirmRemove.value = null
    error.value = ''
    pendingSave.value = null
  },
)

watch(
  () => props.task.teams,
  (teams) => {
    const pending = pendingSave.value
    if (!pending) return
    const saved = teams.find((t) => t.id === pending.teamId)
    if (saved && saved.version > pending.previousVersion) {
      pendingSave.value = null
      if (editing.value === pending.teamId) editing.value = ''
      error.value = ''
    }
  },
)

function edit(row?: CourseAssignmentTeam) {
  editing.value = row?.id ?? safeRandomUuid()
  error.value = ''
  pendingSave.value = null
}

function cancelEdit() {
  editing.value = ''
  error.value = ''
  pendingSave.value = null
}

function confirmRemoveGroup() {
  const row = confirmRemove.value
  if (!row || row.locked || props.disabled) return
  confirmRemove.value = null
  if (editing.value === row.id) editing.value = ''
  if (pendingSave.value?.teamId === row.id) pendingSave.value = null
  emit('change', { action: 'remove_team', id: row.id })
}

function handleSave(payload: SaveTeamPayload) {
  const prior = props.task.teams.find((t) => t.id === payload.team_id)
  pendingSave.value = { teamId: payload.team_id, previousVersion: prior?.version ?? -1 }
  error.value = ''
  emit('change', { action: 'save_team', payload })
}

function handleExtend(user: string, date: string) {
  emit('change', { action: 'extend', user, date })
  error.value = ''
}
</script>
<template>
  <PortalDisclosure trigger-class="font-semibold">
    <template #summary>{{ staff ? 'Gruppen und individuelle Fristen' : 'Individuelle Fristen' }}</template>
    <div class="mt-3 grid gap-4">
      <template v-if="staff">
        <AssignmentGroupCard
          v-for="group in task.teams"
          :key="group.id"
          :group="group"
          :member-names="group.member_ids.map(personName).join(', ')"
          :zone="zone"
          :disabled="disabled"
          @edit="edit"
          @remove="confirmRemove = $event"
        />
        <UButton
          v-if="!editing"
          size="sm"
          color="neutral"
          variant="outline"
          class="justify-self-start"
          :disabled="disabled"
          @click="edit()"
          >Gruppe anlegen</UButton
        >
        <AssignmentGroupForm
          v-else
          :team-id="editing"
          :current="current"
          :default-rubric="task.rubric"
          :zone="zone"
          :roster="roster"
          :disabled="disabled"
          @save="handleSave"
          @remove="confirmRemove = $event"
          @cancel="cancelEdit"
          @error="error = $event"
        />
      </template>

      <AssignmentExtensionForm
        v-if="task.published_version"
        :task="task"
        :zone="zone"
        :roster="roster"
        :disabled="disabled"
        :actor="actor"
        @extend="handleExtend"
        @error="error = $event"
      />
      <p v-else class="text-xs text-muted">
        Individuelle Fristverlängerungen sind erst nach dem Veröffentlichen möglich.
      </p>

      <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
    </div>
  </PortalDisclosure>

  <AssignmentGroupRemoveDialog
    :group="confirmRemove"
    :disabled="disabled"
    @close="confirmRemove = null"
    @confirm="confirmRemoveGroup"
  />
</template>
