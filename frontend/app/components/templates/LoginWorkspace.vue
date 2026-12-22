<script setup lang="ts">
import { useHead, useRouter } from '#imports'
import { Layers } from 'lucide-vue-next'
import { watch } from 'vue'
import LoginForm from '~/components/organisms/LoginForm.vue'
import AcademyPublicLinks from '~/components/templates/AcademyPublicLinks.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'
import { usePortalBrand } from '~/composables/usePortalBrand'

const { name, logo } = usePortalBrand()
useHead(() => ({ title: 'Anmelden · ' + name.value }))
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
    if (allowed) void router.replace('/')
    else if (support) void router.replace('/support/access')
  },
  { immediate: true },
)
</script>

<template>
  <main class="grid min-h-dvh place-items-center bg-canvas px-4 py-10 text-foreground">
    <div class="w-full max-w-md space-y-7">
      <div class="flex items-center justify-center gap-3 font-display text-xl font-semibold tracking-tight">
        <img v-if="logo" :src="logo" alt="" class="size-10 shrink-0 object-contain" />
        <span
          v-else
          class="grid size-10 place-items-center rounded-xl bg-linear-135 from-brand to-brand-deep text-white shadow-sm"
        >
          <Layers aria-hidden="true" class="size-6" />
        </span>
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
