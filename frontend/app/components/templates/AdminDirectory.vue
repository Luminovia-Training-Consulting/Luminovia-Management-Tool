<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue'
import { useRoute, useRouter } from '#imports'
import AsyncState from '~/components/molecules/AsyncState.vue'
import SectionNav, { type SectionNavItem } from '~/components/molecules/SectionNav.vue'
import PageHeader from '~/components/atoms/PageHeader.vue'
import { adminLinks, areas, type AdminContext } from '~/lib/admin'
import type { SettingsContext } from '~/lib/account-settings'
import { portalCardClass, type Tone } from '~/lib/tones'
import { useInstallation } from '~/composables/useInstallation'

const AdminPlatformCompensationCard = defineAsyncComponent(
  () => import('~/components/templates/AdminPlatformCompensationCard.vue'),
)
const AdminPlatformChatProtectionCard = defineAsyncComponent(
  () => import('~/components/templates/AdminPlatformChatProtectionCard.vue'),
)
const AccountRetention = defineAsyncComponent(() => import('~/components/templates/AccountRetention.vue'))

const { capabilities } = useInstallation()
const props = defineProps<{ ctx: AdminContext; systemPath?: string }>()
const route = useRoute()
const router = useRouter()
// Resolve instead of comparing literal paths: finance pages are served by parameterised routes.
const exists = (path: string) => router.resolve(path).matched.length > 0
type AreaId = keyof typeof areas
const look: Record<AreaId, { icon: string; tone: Tone; description: string }> = {
  operations: {
    icon: 'i-lucide-briefcase-business',
    tone: 'peach',
    description: 'Leitstand, Aufträge, Kurse, Vorlagen, Expertisen, Kundendaten und Änderungsanträge',
  },
  directory: {
    icon: 'i-lucide-users-round',
    tone: 'mint',
    description: 'Unternehmen, Personen, Benutzerkonten und Verträge',
  },
  finance: {
    icon: 'i-lucide-wallet',
    tone: 'yellow',
    description: 'Finanzübersicht, Rechnungseingang und Auswertungen der Plattform',
  },
  files: {
    icon: 'i-lucide-folder-open',
    tone: 'pink',
    description: 'Auftragsdateien und andere freigegebene Dokumente durchsuchen',
  },
  platform: {
    icon: 'i-lucide-server-cog',
    tone: 'lilac',
    description: 'E-Mail, System, Erscheinungsbild, White-Label, Ankündigungen, API und Support',
  },
}
const dangerPaths = new Set(['/admin/deletions'])
const areaPath = (id: string) => (exists('/admin/' + id) ? '/admin/' + id : undefined)
const overview = computed(() => route.path === '/admin')
const isPlatform = computed(() => route.path === '/admin/platform')
const isAdmin = computed(() => props.ctx.roles.includes('admin') || props.ctx.roles.includes('owner'))
const systemTarget = computed(() => props.systemPath ?? '/admin/platform/system')
const canViewSystem = computed(() => !props.ctx.academy && isAdmin.value && exists(systemTarget.value))
const canManageCompensation = computed(
  () => !props.ctx.academy && (isAdmin.value || props.ctx.permissions.includes('finance.gross.read')),
)
const canManageChatProtection = computed(() => !props.ctx.academy && isAdmin.value)
const settingsCtx = computed<SettingsContext | undefined>(() => {
  const caps = capabilities.value
  if (!caps || props.ctx.academy || caps.academy) return undefined
  return {
    client: props.ctx.client,
    session: props.ctx.session,
    signal: props.ctx.signal,
    permissions: props.ctx.permissions,
    academy: caps.academy,
    writable: caps.writable,
  }
})
const canManageRetention = computed(
  () =>
    !props.ctx.academy &&
    isAdmin.value &&
    props.ctx.permissions.includes('users.manage') &&
    settingsCtx.value !== undefined,
)
const showGovernance = computed(
  () =>
    isPlatform.value &&
    (canManageCompensation.value ||
      canManageChatProtection.value ||
      canManageRetention.value ||
      canViewSystem.value),
)
const platformWritable = computed(() => capabilities.value?.writable ?? !props.ctx.academy)

const links = computed(() =>
  adminLinks(props.ctx.roles, props.ctx.permissions).filter(
    (link) => exists(link.to) && (link.to !== '/workbench' || capabilities.value?.lms),
  ),
)
const allSections = computed(() =>
  (Object.entries(areas) as [AreaId, string][])
    .map(([id, title]) => ({
      id,
      title,
      ...look[id],
      to: areaPath(id),
      links: links.value.filter((link) => link.area === id && !dangerPaths.has(link.to)),
      danger: links.value.filter((link) => link.area === id && dangerPaths.has(link.to)),
    }))
    .filter((item) => item.links.length || item.danger.length),
)
const platformDangerLinks = computed(() =>
  links.value.filter((link) => link.area === 'platform' && dangerPaths.has(link.to)),
)
type QuickLink = { to: string; label: string; danger?: boolean }
const quick = computed<QuickLink[]>(() => {
  const hasPath = (path: string) => links.value.some((link) => link.to === path)
  const hasPlatformSection = allSections.value.some((section) => section.id === 'platform')
  const items: QuickLink[] = []
  if (
    exists('/admin/platform') &&
    (hasPlatformSection || canManageCompensation.value || canManageChatProtection.value)
  ) {
    items.push({ to: '/admin/platform', label: 'Plattformeinstellungen' })
  }
  if (hasPath('/admin/mail')) {
    items.push({ to: '/admin/mail', label: 'E-Mail & Zustellung' })
  }
  if (hasPath('/admin/platform/lms')) {
    items.push({ to: '/admin/platform/lms', label: 'LMS & Academy' })
  }
  if (canViewSystem.value) {
    items.push({ to: systemTarget.value, label: 'System, Speicher & Releases' })
  }
  if (hasPath('/admin/deletions')) {
    items.push({ to: '/admin/deletions', label: 'Löschvorgänge', danger: true })
  }
  return items
})
const sections = computed(() =>
  allSections.value.filter((item) => overview.value || route.path === '/admin/' + item.id),
)
const pageTitle = computed(() =>
  overview.value
    ? 'Verwaltung'
    : isPlatform.value
      ? 'Plattformeinstellungen'
      : (sections.value[0]?.title ?? 'Verwaltung'),
)
const pageDescription = computed(() =>
  overview.value
    ? 'Alle Verwaltungsbereiche auf einen Blick.'
    : isPlatform.value && showGovernance.value
      ? 'Vergütungsstandards, globaler Kurschat-Schutz, Löschfristen und Plattformbereiche.'
      : sections.value[0]?.description,
)
const nav = computed<SectionNavItem[]>(() => [
  {
    key: 'all',
    label: 'Übersicht',
    to: '/admin',
    icon: 'i-lucide-layout-grid',
    tone: 'blue',
    current: overview.value,
  },
  ...allSections.value.flatMap((item) =>
    item.to
      ? [
          {
            key: item.id,
            label: item.title,
            to: item.to,
            icon: item.icon,
            tone: item.tone,
            current: route.path === item.to,
            count: item.links.length + item.danger.length,
          },
        ]
      : [],
  ),
])
const platformNav = computed<SectionNavItem[]>(() => {
  const hasPath = (path: string) => links.value.some((link) => link.to === path)
  const items: SectionNavItem[] = [
    {
      key: 'admin-overview',
      label: 'Übersicht',
      to: '/admin',
      icon: 'i-lucide-layout-grid',
      tone: 'blue',
    },
    {
      key: 'settings',
      label: 'Plattformeinstellungen',
      to: '/admin/platform',
      icon: 'i-lucide-sliders-horizontal',
      tone: 'lilac',
      current: true,
    },
  ]
  if (hasPath('/admin/mail')) {
    items.push({
      key: 'mail',
      label: 'E-Mail & Zustellung',
      to: '/admin/mail',
      icon: 'i-lucide-mail',
      tone: 'lilac',
    })
  }
  if (canViewSystem.value) {
    items.push({
      key: 'system',
      label: 'System, Speicher & Releases',
      to: systemTarget.value,
      icon: 'i-lucide-server-cog',
      tone: 'lilac',
    })
  }
  if (hasPath('/admin/platform/lms')) {
    items.push({
      key: 'lms',
      label: 'Lernplattform',
      to: '/admin/platform/lms',
      icon: 'i-lucide-graduation-cap',
      tone: 'lilac',
    })
  }
  if (hasPath('/admin/platform/support')) {
    items.push({
      key: 'support',
      label: 'Support',
      to: '/admin/platform/support',
      icon: 'i-lucide-life-buoy',
      tone: 'lilac',
    })
  }
  if (hasPath('/admin/platform/json')) {
    items.push({
      key: 'json',
      label: 'JSON-Import & Export',
      to: '/admin/platform/json',
      icon: 'i-lucide-file-json-2',
      tone: 'lilac',
    })
  }
  if (hasPath('/admin/platform/branding')) {
    items.push({
      key: 'branding',
      label: 'Erscheinungsbild',
      to: '/admin/platform/branding',
      icon: 'i-lucide-palette',
      tone: 'lilac',
    })
  }
  if (hasPath('/admin/white-label')) {
    items.push({
      key: 'white-label',
      label: 'White-Label',
      to: '/admin/white-label',
      icon: 'i-lucide-building-2',
      tone: 'lilac',
    })
  }
  if (hasPath('/admin/announcements')) {
    items.push({
      key: 'announcements',
      label: 'Ankündigungen',
      to: '/admin/announcements',
      icon: 'i-lucide-megaphone',
      tone: 'lilac',
    })
  }
  if (hasPath('/api')) {
    items.push({
      key: 'api',
      label: 'API & Integrationen',
      to: '/api',
      icon: 'i-lucide-code-2',
      tone: 'lilac',
    })
  }
  if (hasPath('/admin/audit')) {
    items.push({
      key: 'audit',
      label: 'Aktivitätsprotokoll',
      to: '/admin/audit',
      icon: 'i-lucide-scroll-text',
      tone: 'lilac',
    })
  }
  if (hasPath('/admin/deletions')) {
    items.push({
      key: 'deletions',
      label: 'Löschvorgänge',
      to: '/admin/deletions',
      icon: 'i-lucide-trash-2',
      tone: 'pink',
    })
  }
  return items
})
</script>
<template>
  <AsyncState v-if="!sections.length && !showGovernance" state="denied" />
  <div v-else class="grid min-w-0 gap-5">
    <PageHeader
      :level="2"
      :title="pageTitle"
      :description="pageDescription"
      :accent="overview ? 'blue' : isPlatform ? 'lilac' : sections[0]?.tone"
    />
    <SectionNav v-if="isPlatform && platformNav.length > 1" label="Plattform & System" :items="platformNav" />
    <SectionNav v-else-if="!isPlatform && nav.length > 2" label="Verwaltungsbereiche" :items="nav" />
    <nav
      v-if="overview && quick.length"
      aria-label="Schnellzugriff"
      class="flex flex-wrap items-center gap-2"
    >
      <span class="text-sm font-medium text-muted">Schnellzugriff</span>
      <UButton
        v-for="link in quick"
        :key="link.to"
        :to="link.to"
        :color="link.danger ? 'error' : 'primary'"
        :variant="link.danger ? 'outline' : 'soft'"
        :icon="link.danger ? 'i-lucide-trash-2' : undefined"
        size="sm"
        class="rounded-full"
        :class="link.danger ? 'border-danger/35 text-danger hover:bg-danger/10' : undefined"
      >
        {{ link.label }}
      </UButton>
    </nav>
    <section
      v-if="showGovernance"
      aria-label="Plattformsteuerung"
      class="grid min-w-0 items-start gap-4 lg:grid-cols-2"
    >
      <AdminPlatformCompensationCard v-if="canManageCompensation" :ctx="ctx" :writable="platformWritable" />
      <AdminPlatformChatProtectionCard
        v-if="canManageChatProtection"
        :ctx="ctx"
        :writable="platformWritable"
      />
      <div v-if="canManageRetention && settingsCtx" class="min-w-0 lg:col-span-2">
        <AccountRetention :ctx="settingsCtx" />
      </div>
    </section>
    <section
      v-if="isPlatform && platformDangerLinks.length"
      class="grid gap-2 rounded-2xl border border-danger/30 bg-danger/5 p-4"
      aria-label="Gefahrenbereich"
    >
      <h3 class="text-xs font-semibold tracking-wide text-danger uppercase">Gefahrenbereich</h3>
      <ul class="grid gap-1.5 sm:grid-cols-2 xl:grid-cols-3">
        <li v-for="link in platformDangerLinks" :key="link.to">
          <NuxtLink
            :to="link.to"
            class="group flex min-h-11 items-center justify-between gap-3 rounded-xl border border-danger/30 bg-surface px-3.5 py-2.5 text-sm font-medium transition-colors hover:bg-danger/10 focus-visible:ring-2 focus-visible:ring-primary focus-visible:outline-none"
            ><span class="wrap-anywhere">{{ link.title }}</span
            ><UIcon name="i-lucide-arrow-right" aria-hidden="true" class="size-4 shrink-0 text-danger"
          /></NuxtLink>
        </li>
      </ul>
    </section>
    <div v-if="sections.length" class="grid min-w-0 items-start gap-4 md:grid-cols-2 xl:grid-cols-3">
      <UCard
        v-for="group in sections.filter((item) => !isPlatform || item.links.length)"
        :key="group.id"
        :class="[
          portalCardClass({ accent: group.tone }),
          'rounded-2xl',
          !overview && 'md:col-span-2 xl:col-span-3',
        ]"
        :ui="{ body: 'grid min-w-0 gap-4 p-5' }"
      >
        <header class="flex min-w-0 items-start gap-3">
          <span class="grid size-11 shrink-0 place-items-center rounded-2xl bg-tone/15 text-tone"
            ><UIcon :name="group.icon" class="size-5" aria-hidden="true"
          /></span>
          <div class="grid min-w-0 flex-1 gap-0.5">
            <h3 class="font-display text-lg leading-tight font-semibold tracking-tight wrap-anywhere">
              <NuxtLink
                v-if="overview && group.to"
                :to="group.to"
                class="rounded-sm hover:text-tone focus-visible:ring-2 focus-visible:ring-primary focus-visible:outline-none"
                >{{ group.title }}</NuxtLink
              >
              <template v-else>{{ isPlatform ? 'Plattformbereiche' : group.title }}</template>
            </h3>
            <p class="text-sm text-muted wrap-anywhere">{{ group.description }}</p>
          </div>
        </header>
        <ul class="grid gap-1.5" :class="!overview && 'sm:grid-cols-2 xl:grid-cols-3'">
          <li v-for="link in group.links" :key="link.to">
            <NuxtLink
              :to="link.to"
              class="group flex min-h-11 items-center justify-between gap-3 rounded-xl border border-hairline/70 bg-surface-muted/40 px-3.5 py-2.5 text-sm font-medium transition-colors hover:border-tone/50 hover:bg-tone/10 focus-visible:ring-2 focus-visible:ring-primary focus-visible:outline-none"
              ><span class="wrap-anywhere">{{ link.title }}</span
              ><UIcon
                name="i-lucide-arrow-right"
                aria-hidden="true"
                class="size-4 shrink-0 text-muted transition-transform group-hover:translate-x-0.5 group-hover:text-tone"
            /></NuxtLink>
          </li>
        </ul>
        <section
          v-if="!isPlatform && group.danger.length"
          class="grid gap-1.5 rounded-xl border border-danger/30 bg-danger/5 p-3"
          aria-label="Gefahrenbereich"
        >
          <h4 class="text-xs font-semibold tracking-wide text-danger uppercase">Gefahrenbereich</h4>
          <ul class="grid gap-1.5" :class="!overview && 'sm:grid-cols-2 xl:grid-cols-3'">
            <li v-for="link in group.danger" :key="link.to">
              <NuxtLink
                :to="link.to"
                class="group flex min-h-11 items-center justify-between gap-3 rounded-xl border border-danger/30 bg-surface px-3.5 py-2.5 text-sm font-medium transition-colors hover:bg-danger/10 focus-visible:ring-2 focus-visible:ring-primary focus-visible:outline-none"
                ><span class="wrap-anywhere">{{ link.title }}</span
                ><UIcon name="i-lucide-arrow-right" aria-hidden="true" class="size-4 shrink-0 text-danger"
              /></NuxtLink>
            </li>
          </ul>
        </section>
      </UCard>
    </div>
  </div>
</template>
