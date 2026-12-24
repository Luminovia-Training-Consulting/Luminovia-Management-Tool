<script setup lang="ts">
import { computed, ref, shallowRef } from 'vue'
import { useCourseQuery } from '~/composables/useCourseQuery'
import { useInstallation } from '~/composables/useInstallation'
import { readGrants, changeGrant, assigned, academyLabels, type Scope } from '~/lib/academy-admin'
import type { AcademyAdministration, AcademyRoleAssignment } from '~/lib/academy-schema'
import SearchField from '~/components/atoms/SearchField.vue'
import Alert from '~/components/ui/Alert.vue'
import Button from '~/components/ui/Button.vue'
import Checkbox from '~/components/ui/Checkbox.vue'
import AcademyScope from '~/components/molecules/AcademyScope.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import CourseFeedback from '~/components/molecules/CourseFeedback.vue'
const props = defineProps<{ directory: AcademyAdministration; id: string }>()
const emit = defineEmits<{ changed: [] }>()
const { capabilities } = useInstallation()
const { value, status, reload, reloadAndWait, save, busy, notice, warning } = useCourseQuery(
  () => props.id,
  (ctx) => readGrants({ ...ctx, directory: props.directory, flags: capabilities.value }, props.id),
  { cacheKey: 'academy:grants' },
)
const scope = ref<Scope>({ role: 'lecturer', organisation_id: null })
const revoke = ref<AcademyRoleAssignment>()
const search = ref('')
const selectedKeys = shallowRef<string[]>([])
const confirmingBulk = ref(false)
const bulkError = ref('')

const grantKey = (grant: AcademyRoleAssignment) => `${grant.role}:${grant.organisation_id ?? ''}`
const canModify = computed(() =>
  Boolean(value.value?.can_write && props.directory.can_write && capabilities.value?.writable),
)
const filteredRoles = computed(() => {
  const roles = value.value?.roles ?? []
  const term = search.value.trim().toLocaleLowerCase('de')
  if (!term) return roles
  return roles.filter((grant) =>
    [academyLabels[grant.role], grant.organisation_name ?? ''].some((item) =>
      item.toLocaleLowerCase('de').includes(term),
    ),
  )
})
const remainingAfterSelection = computed(() => (value.value?.roles.length ?? 0) - selectedKeys.value.length)
const selectedGrants = computed(() => {
  const keySet = new Set(selectedKeys.value)
  return (value.value?.roles ?? []).filter((grant) => keySet.has(grantKey(grant)))
})

function toggleSelect(grant: AcademyRoleAssignment, checked: boolean) {
  const key = grantKey(grant)
  if (checked) {
    if (remainingAfterSelection.value <= 1) return
    if (!selectedKeys.value.includes(key)) selectedKeys.value = [...selectedKeys.value, key]
  } else {
    selectedKeys.value = selectedKeys.value.filter((item) => item !== key)
  }
}

function clearSelection() {
  selectedKeys.value = []
  confirmingBulk.value = false
  bulkError.value = ''
}

async function update(item: Scope, enabled: boolean) {
  if (!value.value || busy.value || warning.value) return
  bulkError.value = ''
  await save((ctx, grants) =>
    changeGrant(
      { ...ctx, directory: props.directory, flags: capabilities.value },
      props.id,
      grants,
      item,
      enabled,
    ),
  )
  revoke.value = undefined
  selectedKeys.value = []
  if (notice.value) emit('changed')
}

async function executeBulkRevoke() {
  if (!value.value || busy.value || warning.value) return
  const targets = [...selectedGrants.value]
  if (!targets.length) return
  if (value.value.roles.length - targets.length < 1) {
    bulkError.value = 'Mindestens eine Rolle muss zugewiesen bleiben.'
    confirmingBulk.value = false
    return
  }
  confirmingBulk.value = false
  bulkError.value = ''
  let revokedCount = 0
  for (const grant of targets) {
    if (!value.value || value.value.roles.length <= 1) break
    if (!assigned(value.value, grant)) continue
    await save((ctx, grants) =>
      changeGrant(
        { ...ctx, directory: props.directory, flags: capabilities.value },
        props.id,
        grants,
        grant,
        false,
      ),
    )
    if (warning.value || !notice.value) break
    revokedCount++
    await reloadAndWait()
  }
  selectedKeys.value = []
  if (revokedCount > 0) emit('changed')
}
</script>
<template>
  <div class="grid gap-4 text-sm">
    <CourseFeedback :notice="notice" :warning="warning" @reload="reload" />
    <Alert v-if="bulkError" tone="destructive">{{ bulkError }}</Alert>
    <AsyncState v-if="!value" :state="status" @retry="reload" />
    <fieldset v-else :disabled="busy || !!warning" class="grid min-w-0 gap-4">
      <SearchField
        v-if="value.roles.length > 4"
        v-model="search"
        label="Rollen durchsuchen"
        placeholder="Rolle oder Organisation"
      />
      <div
        v-if="canModify && value.roles.length > 1 && !revoke"
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline/80 bg-surface-muted/35 px-3 py-2 text-xs"
      >
        <span class="font-medium tabular-nums">{{ selectedKeys.length }} ausgewählt</span>
        <span class="text-muted-foreground">(mind. 1 Rolle muss bleiben)</span>
        <Button v-if="selectedKeys.length" size="sm" variant="ghost" shape="pill" @click="clearSelection">
          Auswahl aufheben
        </Button>
        <Button
          v-if="selectedKeys.length && !confirmingBulk"
          size="sm"
          variant="destructive"
          shape="pill"
          :disabled="remainingAfterSelection < 1"
          @click="confirmingBulk = true"
        >
          Auswahl entziehen ({{ selectedKeys.length }})
        </Button>
      </div>
      <div v-if="confirmingBulk" class="grid gap-3 rounded-xl border border-danger/30 bg-danger/5 p-3">
        <p>{{ selectedGrants.length }} ausgewählte Rolle(n) wirklich entziehen?</p>
        <p v-if="selectedGrants.some((grant) => grant.role === 'participant')" class="text-danger">
          Offene Einschreibungen betroffener Organisationen werden beendet. Abgeschlossene Kurse bleiben im
          Verlauf.
        </p>
        <div class="flex flex-wrap gap-2">
          <Button variant="destructive" shape="pill" @click="executeBulkRevoke">
            Auswahl jetzt entziehen
          </Button>
          <Button variant="outline" shape="pill" @click="confirmingBulk = false">Abbrechen</Button>
        </div>
      </div>
      <p v-if="!filteredRoles.length" class="text-muted-foreground">Keine passenden Rollen.</p>
      <div
        v-for="grant in filteredRoles"
        :key="grantKey(grant)"
        class="flex flex-wrap items-center justify-between gap-2 border-b pb-3"
      >
        <div class="flex min-w-0 items-center gap-2.5">
          <Checkbox
            v-if="canModify && value.roles.length > 1 && !revoke"
            :model-value="selectedKeys.includes(grantKey(grant))"
            :disabled="busy || (!selectedKeys.includes(grantKey(grant)) && remainingAfterSelection <= 1)"
            :aria-label="'Auswählen · ' + academyLabels[grant.role] + ' ' + (grant.organisation_name ?? '')"
            @update:model-value="toggleSelect(grant, Boolean($event))"
          />
          <span class="break-words">{{ academyLabels[grant.role] }} {{ grant.organisation_name }}</span>
        </div>
        <Button
          v-if="canModify && value.roles.length > 1"
          variant="outline"
          size="sm"
          shape="pill"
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
        <div class="flex flex-wrap gap-2">
          <Button variant="destructive" shape="pill" @click="update(revoke, false)">Rolle entziehen</Button>
          <Button variant="outline" shape="pill" @click="revoke = undefined">Abbrechen</Button>
        </div>
      </div>
      <form v-else-if="value.can_grant && canModify" class="grid gap-3" @submit.prevent="update(scope, true)">
        <AcademyScope v-model="scope" label="Zusätzliche Rolle" :directory="directory" />
        <p v-if="assigned(value, scope)" class="text-muted-foreground">Diese Rolle ist bereits zugewiesen.</p>
        <Button type="submit" shape="pill" class="justify-self-start" :disabled="assigned(value, scope)">
          Rolle hinzufügen
        </Button>
      </form>
    </fieldset>
  </div>
</template>
