<script setup lang="ts">
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { useHead, useRoute, useRouter, useRuntimeConfig } from '#imports'
import { z } from 'zod'
import { useInstallation } from '~/composables/useInstallation'
import { useLocale } from '~/composables/useLocale'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { usePortalBrand } from '~/composables/usePortalBrand'
import { sessionRequest } from '~/lib/order-request'
import Button from '~/components/ui/Button.vue'
import HelpBrowser from '~/components/organisms/HelpBrowser.vue'
import AcademyPublicLinks from '~/components/templates/AcademyPublicLinks.vue'
import type { HelpCatalogue } from '../../../shared/help/guide'

const props = withDefaults(
  defineProps<{
    embedded?: boolean
    basePath?: string
  }>(),
  { embedded: false, basePath: '/help' },
)

const staffPermissions = new Set([
  'users.manage',
  'courses.manage',
  'jobs.manage',
  'organisations.manage',
  'taxonomy.manage',
  'contracts.manage',
  'mail.settings.manage',
  'announcements.manage',
  'support.manage',
  'audit.read',
  'audit.activity.read',
  'finance.gross.read',
  'finance.manage',
])
const staffRoles = new Set(['owner', 'admin', 'management', 'academy_admin', 'coordinator', 'support'])
const staffInternalTopicIds = new Set([
  'admin',
  'accounts',
  'admin-people',
  'audit',
  'topics',
  'clients',
  'lecturer-finance',
  'premium-lms',
  'course-integrations',
])
const staffAcademyTopicIds = new Set([
  'academy-manage-courses',
  'academy-lms-access',
  'academy-branding',
  'academy-integrations',
])
const academyLmsTopicIds = new Set([
  'academy-classes',
  'academy-teaching',
  'academy-schedule',
  'academy-assessments',
  'academy-lms-access',
])

const { name, logo } = usePortalBrand()
const client = usePortal()
const { authenticated, session, permissions } = usePortalAuth()
const { locale, setLocale } = useLocale()
const installation = useInstallation()
const route = useRoute()
const router = useRouter()
const edition = useRuntimeConfig().public.installationEdition
const isInternal = edition === 'internal'

const catalog: HelpCatalogue = isInternal
  ? (await import('../../../shared/help/catalog')).default
  : (await import('../../../shared/help/academy-catalog')).default
const lmsTopicIds = isInternal
  ? new Set((await import('../../../shared/help/lms-catalog')).default.map((item) => item.id))
  : academyLmsTopicIds
const staffTopicIds = isInternal ? staffInternalTopicIds : staffAcademyTopicIds

const langOverride = ref<'de' | 'en' | undefined>(
  route.query.lang === 'en' ? 'en' : route.query.lang === 'de' ? 'de' : undefined,
)
watch(
  () => route.query.lang,
  (value) => {
    langOverride.value = value === 'en' ? 'en' : value === 'de' ? 'de' : undefined
  },
)
const lang = computed<'de' | 'en'>(() => langOverride.value ?? locale.value)
function toggleLang() {
  const next = lang.value === 'de' ? 'en' : 'de'
  langOverride.value = next
  void setLocale(next)
  void router.replace({
    path: props.basePath,
    query: { ...route.query, lang: next },
  })
}

const word = (de: string, en: string) => (lang.value === 'de' ? de : en)
const roles = shallowRef<string[]>([])
let roleController: AbortController | undefined

watch(
  [authenticated, () => session.value?.user.id],
  async ([active]) => {
    roleController?.abort()
    roles.value = []
    const actor = session.value
    if (!active || !client || !actor) return
    roleController = new AbortController()
    const { signal } = roleController
    try {
      const data = await sessionRequest(
        client,
        actor,
        'session_directory',
        { p_lookup: 'roles', user: actor.user.id },
        signal,
      )
      if (!signal.aborted) roles.value = z.array(z.string()).parse(data)
    } catch {
      if (!signal.aborted) roles.value = []
    }
  },
  { immediate: true },
)
onScopeDispose(() => roleController?.abort())

const isStaff = computed(
  () =>
    permissions.value.some((perm) => staffPermissions.has(perm)) ||
    roles.value.some((role) => staffRoles.has(role)),
)

const lmsAvailable = computed(() => {
  if (!authenticated.value) return true
  if (isInternal) return installation.capabilities.value?.lms === true
  return installation.capabilities.value?.lms !== false
})

const rawTopic = computed(() => (typeof route.query.topic === 'string' ? route.query.topic : undefined))
const rawArea = computed(() => (typeof route.query.area === 'string' ? route.query.area : ''))
const selectedTitle = computed(() => {
  const normalized = rawTopic.value === 'wiki' ? 'forum' : rawTopic.value
  return catalog.modules.find((item) => item.id === normalized)?.title[lang.value]
})

function resolveTarget(path: string) {
  return router.resolve(path).matched.length > 0 ? path : undefined
}

function navigate(nextQuery: { area?: string; topic?: string }) {
  void router.push({
    path: props.basePath,
    query: {
      ...route.query,
      area: nextQuery.area,
      topic: nextQuery.topic,
    },
  })
}

if (!props.embedded) {
  useHead(() => ({ title: (selectedTitle.value ?? word('Hilfe', 'Help')) + ' · ' + name.value }))
}
</script>
<template>
  <HelpBrowser
    :catalog="catalog"
    :lms-topic-ids="lmsTopicIds"
    :staff-topic-ids="staffTopicIds"
    :lms-available="lmsAvailable"
    :authenticated="authenticated"
    :is-staff="isStaff"
    :lang="lang"
    :topic="rawTopic"
    :area="rawArea"
    :base-path="basePath"
    :embedded="embedded"
    :brand-name="name"
    :brand-logo="logo"
    :is-internal="isInternal"
    :resolve-target="resolveTarget"
    @toggle-lang="toggleLang"
    @navigate="navigate"
  >
    <template #support-link>
      <NuxtLink to="/support?new=1">{{ word('Support kontaktieren', 'Contact support') }}</NuxtLink>
    </template>
    <template #header-actions>
      <Button as-child>
        <NuxtLink :to="authenticated ? '/' : '/login'">{{
          authenticated ? word('Zum Portal', 'Open portal') : word('Anmelden', 'Sign in')
        }}</NuxtLink>
      </Button>
    </template>
    <template #open-target="{ target }">
      <NuxtLink :to="target">{{ word('Bereich öffnen', 'Open section') }}</NuxtLink>
    </template>
    <template v-if="!embedded" #footer>
      <AcademyPublicLinks />
    </template>
  </HelpBrowser>
</template>
