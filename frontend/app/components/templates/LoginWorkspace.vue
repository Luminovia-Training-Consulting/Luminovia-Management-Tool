<script setup lang="ts">
import { useHead, useRoute, useRouter } from '#imports'
import { watch } from 'vue'
import LoginForm from '~/components/organisms/LoginForm.vue'
import AcademyPublicLinks from '~/components/templates/AcademyPublicLinks.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { usePortalBrand } from '~/composables/usePortalBrand'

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
    trimmed.startsWith('/login/')
  ) {
    return '/'
  }
  try {
    const resolved = new URL(trimmed, 'http://portal.local')
    if (resolved.origin !== 'http://portal.local') return '/'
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

watch(
  [authenticated, supportSession],
  ([allowed, support]) => {
    if (allowed) void router.replace(safeReturnTo(route.query.returnTo))
    else if (support) void router.replace('/support/access')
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
        :busy="busy"
        :error="error"
        :notice="notice"
        :connected="connected"
        :factors="factors"
        :enrollment="enrollment"
        :enrollment-required="enrollmentRequired"
        :password-required="passwordRequired"
        :link-type="linkType"
        @sign-in="signIn"
        @sign-out="signOut"
        @verify="verify"
        @recheck="recheck"
        @enroll="startEnrollment"
        @password="setPassword"
        @accept="acceptLink"
        @dismiss="dismissLink"
        @reset="requestReset"
      />
      <NuxtLink to="/help" class="block text-center text-sm underline underline-offset-4"
        >Hilfe zur Anmeldung</NuxtLink
      >
      <AcademyPublicLinks />
    </div>
  </main>
</template>
