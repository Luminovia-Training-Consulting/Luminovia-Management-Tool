<script setup lang="ts">
import { useHead, useRoute, useRouter } from '#imports'
import { computed, ref, watch } from 'vue'
import LoginForm from '~/components/organisms/LoginForm.vue'
import AcademyPublicLinks from '~/components/templates/AcademyPublicLinks.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { usePortalBrand } from '~/composables/usePortalBrand'
import { readStorage, removeStorage, writeStorage } from '~/lib/storage'

const RETURN_TO_KEY = 'luminovia.auth.return-to'

function safeReturnTo(raw: unknown): string {
  if (typeof raw !== 'string') return '/'
  const trimmed = raw.trim()
  if (
    !trimmed.startsWith('/') ||
    trimmed.startsWith('//') ||
    trimmed.includes('\\') ||
    /\p{Cc}/u.test(trimmed) ||
    trimmed === '/login' ||
    trimmed.startsWith('/login?') ||
    trimmed.startsWith('/login/') ||
    trimmed.startsWith('/login#')
  ) {
    return '/'
  }
  try {
    const resolved = new URL(trimmed, 'http://portal.local')
    if (
      resolved.origin !== 'http://portal.local' ||
      !resolved.pathname.startsWith('/') ||
      resolved.pathname.startsWith('//') ||
      resolved.pathname === '/login' ||
      resolved.pathname.startsWith('/login/') ||
      resolved.pathname === '/auth/callback'
    ) {
      return '/'
    }
    return resolved.pathname + resolved.search + resolved.hash
  } catch {
    return '/'
  }
}

const { name, mark } = usePortalBrand()
useHead(() => ({ title: 'Anmelden · ' + name.value }))
const route = useRoute()
const router = useRouter()
const configured = !!usePortal()
const {
  authenticated,
  supportSession,
  ready,
  busy,
  error,
  notice,
  connected,
  factors,
  enrollmentRequired,
  enrollment,
  passwordRequired,
  linkType,
  signIn,
  signOut,
  verify,
  recheck,
  startEnrollment,
  setPassword,
  acceptLink,
  dismissLink,
  requestReset,
} = usePortalAuth()

const storedReturnTo = ref('/')
const linkDead = ref(false)
const acceptingLink = ref(false)
const effectiveLinkType = computed(() => (linkDead.value && linkType.value ? 'invalid' : linkType.value))

watch(
  () => route.query.returnTo,
  (raw) => {
    if (raw !== undefined) {
      const sanitized = safeReturnTo(raw)
      storedReturnTo.value = sanitized
      if (sanitized !== '/') writeStorage(RETURN_TO_KEY, sanitized, 'session')
      else removeStorage(RETURN_TO_KEY, 'session')
      return
    }
    const persisted = readStorage(RETURN_TO_KEY, 'session')
    storedReturnTo.value = persisted ? safeReturnTo(persisted) : '/'
  },
  { immediate: true },
)

watch(linkType, (next) => {
  if (!next) linkDead.value = false
})

async function handleAcceptLink() {
  if (acceptingLink.value || linkDead.value || busy.value) return
  acceptingLink.value = true
  try {
    await acceptLink()
    // portal-auth keeps linkType set when OTP/PKCE verification fails; mark dead tokens invalid so the submit button clears.
    if (
      linkType.value &&
      linkType.value !== 'invalid' &&
      error.value &&
      !authenticated.value &&
      !connected.value
    ) {
      linkDead.value = true
    }
  } finally {
    acceptingLink.value = false
  }
}

function handleDismissLink() {
  linkDead.value = false
  dismissLink()
}

watch(
  [authenticated, supportSession],
  ([allowed, support]) => {
    if (allowed) {
      const target =
        route.query.returnTo !== undefined
          ? safeReturnTo(route.query.returnTo)
          : safeReturnTo(storedReturnTo.value)
      storedReturnTo.value = '/'
      removeStorage(RETURN_TO_KEY, 'session')
      void router.replace(target)
    } else if (support) {
      storedReturnTo.value = '/'
      removeStorage(RETURN_TO_KEY, 'session')
      void router.replace('/support/access')
    }
  },
  { immediate: true },
)
</script>

<template>
  <main class="grid min-h-dvh place-items-center bg-canvas px-4 py-10 text-default">
    <div class="w-full max-w-md space-y-7">
      <div class="flex items-center justify-center gap-3 font-display text-xl font-semibold tracking-tight">
        <img :src="mark" alt="" class="size-10 shrink-0 object-contain" />
        <span class="wrap-anywhere">{{ name }}</span>
      </div>
      <LoginForm
        :configured="configured"
        :ready="ready"
        :busy="busy || acceptingLink"
        :error="error"
        :notice="notice"
        :connected="connected"
        :factors="factors"
        :enrollment="enrollment"
        :enrollment-required="enrollmentRequired"
        :password-required="passwordRequired"
        :link-type="effectiveLinkType"
        @sign-in="signIn"
        @sign-out="signOut"
        @verify="verify"
        @recheck="recheck"
        @enroll="startEnrollment"
        @password="setPassword"
        @accept="handleAcceptLink"
        @dismiss="handleDismissLink"
        @reset="requestReset"
      />
      <NuxtLink to="/help" class="block text-center text-sm underline underline-offset-4"
        >Hilfe zur Anmeldung</NuxtLink
      >
      <AcademyPublicLinks />
    </div>
  </main>
</template>
