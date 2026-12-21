<script setup lang="ts">
import { ref } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useInstallation } from '~/composables/useInstallation'
import { readGrants, changeGrant, assigned, academyLabels, type Scope } from '~/lib/academy-admin'
import type { AcademyAdministration, AcademyRoleAssignment } from '~/lib/academy-schema'
import Button from '~/components/ui/Button.vue'
import AcademyScope from '~/components/molecules/AcademyScope.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
const props = defineProps<{ directory: AcademyAdministration; id: string }>()
const emit = defineEmits<{ changed: [] }>()
const { capabilities } = useInstallation()
const { value, status, reload, save, busy, notice, warning } = useCourseQuery(
  () => props.id,
  (ctx) => readGrants({ ...ctx, directory: props.directory, flags: capabilities.value }, props.id),
)
const scope = ref<Scope>({ role: 'lecturer', organisation_id: null })
const revoke = ref<AcademyRoleAssignment>()
async function update(item: Scope, enabled: boolean) {
  if (!value.value || busy.value || warning.value) return
  await save((ctx, grants) =>
    changeGrant(
      { ...ctx, directory: props.directory, flags: capabilities.value },
      props.id,
      grants,
      item,
      enabled,
    ),
  )
  if (notice.value) emit('changed')
}
</script>
<template>
  <div class="grid gap-4 text-sm">
    <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
    <AsyncState v-if="!value" :state="status" @retry="reload" />
    <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-4">
      <div
        v-for="grant in value.roles"
        :key="grant.role + grant.organisation_id"
        class="flex flex-wrap items-center justify-between gap-2 border-b pb-3"
      >
        <span class="break-words">{{ academyLabels[grant.role] }} {{ grant.organisation_name }}</span>
        <Button
          v-if="value.can_write && value.roles.length > 1 && directory.can_write && capabilities?.writable"
          variant="outline"
          size="sm"
          :aria-label="'Entziehen · ' + academyLabels[grant.role] + ' ' + (grant.organisation_name ?? '')"
          @click="revoke = grant"
          >Entziehen</Button
        >
      </div>
      <div v-if="revoke" class="grid gap-3">
        <p>Rolle „{{ academyLabels[revoke.role] }} {{ revoke.organisation_name }}“ entziehen?</p>
        <p v-if="revoke.role === 'participant'" class="text-danger">
          Offene Einschreibungen dieser Organisation werden beendet. Abgeschlossene Kurse bleiben im Verlauf.
        </p>
        <Button variant="destructive" @click="update(revoke, false)">Rolle entziehen</Button>
        <Button variant="outline" @click="revoke = undefined">Abbrechen</Button>
      </div>
      <form
        v-else-if="value.can_grant && value.can_write && directory.can_write && capabilities?.writable"
        class="grid gap-3"
        @submit.prevent="update(scope, true)"
      >
        <AcademyScope v-model="scope" label="Zusätzliche Rolle" :directory="directory" />
        <p v-if="assigned(value, scope)" class="text-muted-foreground">Diese Rolle ist bereits zugewiesen.</p>
        <Button type="submit" :disabled="assigned(value, scope)">Rolle hinzufügen</Button>
      </form>
    </fieldset>
  </div>
</template>
