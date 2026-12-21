<script setup lang="ts">
import { computed } from 'vue'
import Select from '~/components/ui/Select.vue'
import { academyLabels, scopedRole, type Scope } from '~/lib/academy-admin'
import { academyAccountRole, type AcademyAdministration } from '~/lib/academy-schema'
const props = defineProps<{ directory: AcademyAdministration; label: string }>()
const scope = defineModel<Scope>({ required: true })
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
</script>
<template>
  <label class="grid gap-1"
    >{{ label
    }}<Select v-model="role"
      ><option v-for="item in roles" :key="item" :value="item">{{ academyLabels[item] }}</option></Select
    ></label
  >
  <label v-if="scopedRole(scope.role)" class="grid gap-1"
    >Organisation<Select v-model="organisation" required
      ><option value="" disabled>Organisation auswählen</option>
      <option v-for="item in directory.organisations" :key="item.id" :value="item.id">
        {{ item.name }}
      </option></Select
    >
    <span v-if="!directory.organisations.length" class="text-muted-foreground"
      >Bitte zuerst eine Organisation anlegen.</span
    ></label
  >
</template>
