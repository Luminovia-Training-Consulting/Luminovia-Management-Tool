<script setup lang="ts">
import { computed, ref } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import { academyLabels, scopedRole, type Scope } from '~/lib/academy-admin'
import { academyAccountRole, type AcademyAdministration } from '~/lib/academy-schema'
const props = defineProps<{ directory: AcademyAdministration; label: string }>()
const scope = defineModel<Scope>({ required: true })
const orgSearch = ref('')
const role = computed({
  get: () => scope.value.role,
  set: (value: string) => (scope.value = { role: academyAccountRole.parse(value), organisation_id: null }),
})
const organisation = computed({
  get: () => scope.value.organisation_id ?? undefined,
  set: (value: string | undefined) =>
    (scope.value = { role: scope.value.role, organisation_id: value || null }),
})
const roleItems = computed(() =>
  academyAccountRole.options
    .filter((item) => item !== 'management' || props.directory.can_create_management)
    .map((item) => ({ label: academyLabels[item], value: item })),
)
const organisationItems = computed(() => {
  const term = orgSearch.value.trim().toLocaleLowerCase('de')
  const list = !term
    ? props.directory.organisations
    : props.directory.organisations.filter(
        (item) => item.id === scope.value.organisation_id || item.name.toLocaleLowerCase('de').includes(term),
      )
  return list.map((item) => ({ label: item.name, value: item.id }))
})
</script>
<template>
  <label class="grid gap-1"
    >{{ label }}<USelect v-model="role" :items="roleItems" value-key="value" label-key="label" class="w-full"
  /></label>
  <div v-if="scopedRole(scope.role)" class="grid gap-2">
    <SearchField
      v-if="directory.organisations.length > 8"
      v-model="orgSearch"
      label="Organisationen filtern"
      placeholder="Organisationsname suchen"
    />
    <label class="grid gap-1"
      >Organisation<USelect
        v-model="organisation"
        :items="organisationItems"
        value-key="value"
        label-key="label"
        placeholder="Organisation auswählen"
        required
        class="w-full"
      />
      <span v-if="!directory.organisations.length" class="text-muted-foreground"
        >Bitte zuerst eine Organisation anlegen.</span
      ></label
    >
  </div>
</template>
