<script setup lang="ts">
import { computed, ref } from 'vue'
import SearchField from '~/components/atoms/SearchField.vue'
import Select from '~/components/ui/Select.vue'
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
  get: () => scope.value.organisation_id ?? '',
  set: (value: string) => (scope.value = { role: scope.value.role, organisation_id: value || null }),
})
const roles = computed(() =>
  academyAccountRole.options.filter((item) => item !== 'management' || props.directory.can_create_management),
)
const filteredOrganisations = computed(() => {
  const term = orgSearch.value.trim().toLocaleLowerCase('de')
  if (!term) return props.directory.organisations
  return props.directory.organisations.filter(
    (item) => item.id === scope.value.organisation_id || item.name.toLocaleLowerCase('de').includes(term),
  )
})
</script>
<template>
  <label class="grid gap-1"
    >{{ label
    }}<Select v-model="role"
      ><option v-for="item in roles" :key="item" :value="item">{{ academyLabels[item] }}</option></Select
    ></label
  >
  <div v-if="scopedRole(scope.role)" class="grid gap-2">
    <SearchField
      v-if="directory.organisations.length > 8"
      v-model="orgSearch"
      label="Organisationen filtern"
      placeholder="Organisationsname suchen"
    />
    <label class="grid gap-1"
      >Organisation<Select v-model="organisation" required
        ><option value="" disabled>Organisation auswählen</option>
        <option v-for="item in filteredOrganisations" :key="item.id" :value="item.id">
          {{ item.name }}
        </option></Select
      >
      <span v-if="!directory.organisations.length" class="text-muted-foreground"
        >Bitte zuerst eine Organisation anlegen.</span
      ></label
    >
  </div>
</template>
