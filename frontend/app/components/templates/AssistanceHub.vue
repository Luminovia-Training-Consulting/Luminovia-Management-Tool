<script setup lang="ts">
import { computed, defineAsyncComponent, watch } from 'vue'
import { useRoute, useRuntimeConfig } from '#imports'
import PageHeader from '~/components/atoms/PageHeader.vue'
import SectionNav, { type SectionNavItem } from '~/components/molecules/SectionNav.vue'
import { useAcademyAuthority } from '~/composables/useAcademyAuthority'
import { useLocale } from '~/composables/useLocale'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { useSessionRoles } from '~/composables/useSessionRoles'
import { hasAdminAccess } from '~/lib/navigation'

const HelpCatalog = defineAsyncComponent(() => import('~/components/templates/HelpCatalog.vue'))

const route = useRoute()
const { permissions } = usePortalAuth()
const { directory } = useAcademyAuthority()
const { locale, hydrateLocale } = useLocale()
const isInternal = useRuntimeConfig().public.installationEdition === 'internal'
const { roles } = useSessionRoles(() => isInternal)
const canAcademyAdmin = computed(() => !isInternal && Boolean(directory.value))
const canManageSupport = computed(() => isInternal && permissions.value.includes('support.manage'))
const canViewSupportAccess = computed(() => !isInternal && canAcademyAdmin.value)
const canViewApi = computed(() =>
  isInternal
    ? roles.value.includes('admin') || roles.value.includes('owner') || hasAdminAccess(permissions.value)
    : canAcademyAdmin.value,
)
watch(
  () => route.query.lang,
  (value) => {
    if (value === 'de' || value === 'en') hydrateLocale(value)
  },
  { immediate: true },
)
const isEnglish = computed(() => {
  if (route.query.lang === 'en') return true
  if (route.query.lang === 'de') return false
  return locale.value === 'en'
})
const troubleshootingLink = computed(() => ({
  path: '/assistance',
  query: {
    topic: 'troubleshooting',
    ...(route.query.lang === 'de' || route.query.lang === 'en' ? { lang: route.query.lang } : {}),
  },
}))
const word = (de: string, en: string) => (isEnglish.value ? en : de)
const navItems = computed<SectionNavItem[]>(() => {
  const items: SectionNavItem[] = [
    {
      key: 'faq',
      label: word('Hilfe & FAQ', 'Help & FAQ'),
      to: '#help-catalog',
      icon: 'i-lucide-book-open',
      tone: 'mint',
      current: true,
    },
  ]
  if (isInternal) {
    items.push({
      key: 'tickets',
      label: word('Meine Tickets', 'My tickets'),
      to: '/support',
      icon: 'i-lucide-life-buoy',
      tone: 'pink',
    })
  } else if (canViewSupportAccess.value) {
    items.push({
      key: 'support-access',
      label: word('Supportzugriff', 'Support access'),
      to: '/support/access',
      icon: 'i-lucide-shield-check',
      tone: 'pink',
    })
  }
  if (canManageSupport.value) {
    items.push({
      key: 'inbox',
      label: word('Support-Posteingang', 'Support inbox'),
      to: '/admin/platform/support',
      icon: 'i-lucide-inbox',
      tone: 'yellow',
    })
  }
  if (canViewApi.value) {
    items.push({
      key: 'api',
      label: word('API & Integrationen', 'API & integrations'),
      to: '/api',
      icon: 'i-lucide-code-2',
      tone: 'lilac',
    })
  }
  return items
})
</script>
<template>
  <section class="grid min-w-0 gap-4">
    <PageHeader
      accent="mint"
      compact
      :level="2"
      :title="word('Hilfe & Support', 'Help & support')"
      :description="
        isInternal
          ? word(
              'Anleitungen für deine Arbeit im Portal und Lösungen für häufige Probleme.',
              'Guides for your work in the portal and solutions to common issues.',
            )
          : word(
              'Anleitungen zur Akademie und Lösungen für häufige Probleme.',
              'Academy guides and solutions to common issues.',
            )
      "
    >
      <template #actions>
        <UButton :to="troubleshootingLink" color="neutral" variant="outline" size="sm" class="rounded-full">
          {{ word('Probleme lösen', 'Troubleshooting') }}
        </UButton>
        <UButton
          v-if="isInternal"
          to="/support?new=1"
          color="primary"
          variant="solid"
          size="sm"
          class="rounded-full"
        >
          {{ word('Problem melden', 'Report a problem') }}
        </UButton>
        <UButton
          v-else-if="canViewSupportAccess"
          to="/support/access"
          color="neutral"
          variant="outline"
          size="sm"
          class="rounded-full"
        >
          {{ word('Supportzugriff', 'Support access') }}
        </UButton>
      </template>
    </PageHeader>
    <SectionNav
      v-if="navItems.length > 1"
      :label="word('Hilfebereiche', 'Support sections')"
      :items="navItems"
    />
    <div id="help-catalog" class="scroll-mt-6">
      <HelpCatalog embedded base-path="/assistance" />
    </div>
  </section>
</template>
