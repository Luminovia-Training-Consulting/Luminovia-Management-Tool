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
  UserCheck,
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
  lecturerView?: boolean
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
const sectionOrder: FinanceSection[] = [
  'analytics',
  'overview',
  'accounting',
  'incoming',
  'exports',
  'learning',
]
const access = computed(() => financeWorkspaceAccess(props.roles, props.permissions))
const links = computed(() => {
  const allowed = access.value[props.scope]
  return sectionOrder.filter(
    (section) =>
      allowed[section] &&
      (section !== 'learning' || props.learning) &&
      (section !== 'overview' || props.scope !== 'staff' || props.permissions.includes('finance.manage')),
  )
})
const items = computed<SectionNavItem[]>(() => {
  const navItems: SectionNavItem[] = []
  for (const key of links.value) {
    navItems.push({
      key,
      label: labels[key],
      to: financeRoots[props.scope] + financeSections[key],
      current: key === props.section && !(key === 'analytics' && props.lecturerView),
      ...look[key],
    })
    if (key === 'analytics' && props.scope === 'staff' && access.value.staff.lecturerFinance) {
      navItems.push({
        key: 'lecturer',
        label: 'Abrechnung je Lehrkraft',
        to: '/admin/finance/analytics?view=lecturer',
        current: Boolean(props.lecturerView),
        icon: UserCheck,
        tone: 'mint',
      })
    }
  }
  if (
    props.scope === 'staff' &&
    access.value.staff.lecturerFinance &&
    !navItems.some((item) => item.key === 'lecturer')
  ) {
    navItems.push({
      key: 'lecturer',
      label: 'Abrechnung je Lehrkraft',
      to: '/admin/finance/analytics?view=lecturer',
      current: Boolean(props.lecturerView),
      icon: UserCheck,
      tone: 'mint',
    })
  }
  return navItems
})
const scopeLook = {
  personal: { label: 'Mein Konto', icon: UserRound },
  company: { label: 'Firmenkonto', icon: Building2 },
  staff: { label: 'Verwaltung', icon: ShieldCheck },
} as const
const order: FinanceScope[] = ['personal', 'company', 'staff']
function reachable(scope: FinanceScope, section: FinanceSection) {
  const allowed = access.value[scope]
  return (
    allowed[section] &&
    (section !== 'learning' || props.learning) &&
    (section !== 'overview' || scope !== 'staff' || props.permissions.includes('finance.manage'))
  )
}
/** Every other scope the user may open; keeps the current tab whenever the target scope has it. */
const switches = computed(() =>
  order
    .filter((scope) => scope !== props.scope)
    .flatMap((scope) => {
      const target = reachable(scope, props.section)
        ? props.section
        : sectionOrder.find((section) => reachable(scope, section))
      if (!target) return []
      return [{ scope, to: financeRoots[scope] + financeSections[target], ...scopeLook[scope] }]
    }),
)
</script>
<template>
  <SectionNav label="Finanzbereich" :items="items">
    <Button v-for="entry in switches" :key="entry.scope" as-child variant="tinted" shape="pill" size="sm"
      ><NuxtLink :to="entry.to"
        ><component :is="entry.icon" aria-hidden="true" />{{ entry.label }}</NuxtLink
      ></Button
    >
  </SectionNav>
</template>
