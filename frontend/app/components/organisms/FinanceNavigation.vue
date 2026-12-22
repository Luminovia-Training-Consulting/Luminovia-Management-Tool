<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink } from 'vue-router'
import {
  financeRoots,
  financeSections,
  financeWorkspaceAccess,
  type FinanceScope,
  type FinanceSection,
} from '~/lib/finance-routes'
const props = defineProps<{
  roles: string[]
  learning: boolean
  permissions: readonly string[]
  scope: FinanceScope
  section: FinanceSection
}>()
const labels = {
  overview: 'Rechnungen',
  accounting: 'Rechnungsbuch',
  exports: 'Exporte',
  incoming: 'Eingangsprüfung',
  analytics: 'Auswertung',
  learning: 'Lernbericht',
}
const access = computed(() => financeWorkspaceAccess(props.roles, props.permissions))
const links = computed(() => {
  const allowed = access.value[props.scope]
  return (Object.keys(financeSections) as FinanceSection[]).filter(
    (section) =>
      allowed[section] &&
      (section !== 'learning' || props.learning) &&
      (section !== 'overview' || props.scope !== 'staff' || props.permissions.includes('finance.manage')),
  )
})
const staffTarget = computed(() => {
  const staff = access.value.staff
  if (staff.overview) return financeRoots.staff
  if (staff.incoming) return financeRoots.staff + financeSections.incoming
  if (staff.analytics) return financeRoots.staff + financeSections.analytics
  return null
})
</script>
<template>
  <nav aria-label="Finanzbereich" class="flex flex-wrap gap-1 border-b pb-2 text-sm">
    <RouterLink
      v-for="key in links"
      :key="key"
      :to="financeRoots[scope] + financeSections[key]"
      :aria-current="key === section ? 'page' : undefined"
      class="rounded-md px-3 py-3 hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring"
      :class="
        key === section ? 'bg-secondary font-medium text-secondary-foreground' : 'text-muted-foreground'
      "
      >{{ labels[key] }}</RouterLink
    >
    <RouterLink
      v-if="scope !== 'company' && roles.includes('client')"
      :to="financeRoots.company"
      class="rounded-md px-3 py-3 font-medium text-primary hover:underline focus-visible:ring-2 focus-visible:ring-ring"
      >Firmenkonto</RouterLink
    >
    <RouterLink
      v-if="scope === 'company' && access.personal.overview"
      :to="financeRoots.personal"
      class="rounded-md px-3 py-3 font-medium text-primary hover:underline focus-visible:ring-2 focus-visible:ring-ring"
      >Mein Konto</RouterLink
    >
    <RouterLink
      v-if="scope === 'company' && staffTarget"
      :to="staffTarget"
      class="rounded-md px-3 py-3 font-medium text-primary hover:underline focus-visible:ring-2 focus-visible:ring-ring"
      >Verwaltung</RouterLink
    >
  </nav>
</template>
