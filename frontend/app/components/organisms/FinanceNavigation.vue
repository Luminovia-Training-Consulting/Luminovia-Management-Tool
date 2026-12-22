<script setup lang="ts">
import { computed, type Component } from 'vue'
import {
  BookOpenCheck,
  Building2,
  ChartColumn,
  FileDown,
  Inbox,
  NotebookTabs,
  ReceiptText,
  ShieldCheck,
  UserRound,
} from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import SectionNav, { type SectionNavItem } from '~/components/molecules/SectionNav.vue'
import type { Tone } from '~/lib/tones'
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
const look: Record<FinanceSection, { icon: Component; tone: Tone }> = {
  overview: { icon: ReceiptText, tone: 'blue' },
  accounting: { icon: NotebookTabs, tone: 'mint' },
  exports: { icon: FileDown, tone: 'yellow' },
  incoming: { icon: Inbox, tone: 'peach' },
  analytics: { icon: ChartColumn, tone: 'lilac' },
  learning: { icon: BookOpenCheck, tone: 'pink' },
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
const items = computed<SectionNavItem[]>(() =>
  links.value.map((key) => ({
    key,
    label: labels[key],
    to: financeRoots[props.scope] + financeSections[key],
    current: key === props.section,
    ...look[key],
  })),
)
const staffTarget = computed(() => {
  const staff = access.value.staff
  if (staff.overview) return financeRoots.staff
  if (staff.incoming) return financeRoots.staff + financeSections.incoming
  if (staff.analytics) return financeRoots.staff + financeSections.analytics
  return null
})
</script>
<template>
  <SectionNav label="Finanzbereich" :items="items">
    <Button
      v-if="scope !== 'company' && roles.includes('client')"
      as-child
      variant="tinted"
      shape="pill"
      size="sm"
      ><NuxtLink :to="financeRoots.company"><Building2 aria-hidden="true" />Firmenkonto</NuxtLink></Button
    >
    <Button
      v-if="scope === 'company' && access.personal.overview"
      as-child
      variant="tinted"
      shape="pill"
      size="sm"
      ><NuxtLink :to="financeRoots.personal"><UserRound aria-hidden="true" />Mein Konto</NuxtLink></Button
    >
    <Button v-if="scope === 'company' && staffTarget" as-child variant="tinted" shape="pill" size="sm"
      ><NuxtLink :to="staffTarget"><ShieldCheck aria-hidden="true" />Verwaltung</NuxtLink></Button
    >
  </SectionNav>
</template>
