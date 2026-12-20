<script setup lang="ts">
import { Layers } from 'lucide-vue-next'
import { useHead, useRouter } from '#imports'
import { watch } from 'vue'
import LoginForm from '~/components/organisms/LoginForm.vue'
import { usePortal } from '~/composables/usePortal'
import { usePortalAuth } from '~/composables/usePortalAuth'

definePageMeta({ alias: '/auth/callback' })
useHead({ title: 'Anmelden · Luminovia' })
const router = useRouter()
const configured = !!usePortal()
const {
  authenticated,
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
  authenticated,
  (allowed) => {
    if (allowed) void router.replace('/')
  },
  { immediate: true },
)
</script>

<template>
  <main class="grid min-h-dvh place-items-center bg-background px-4 py-10 text-foreground">
    <div class="w-full max-w-md space-y-7">
      <div class="flex items-center justify-center gap-3 text-xl font-semibold tracking-tight">
        <span class="grid size-10 place-items-center rounded-xl bg-primary text-primary-foreground">
          <Layers aria-hidden="true" class="size-6" />
        </span>
        Luminovia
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
    </div>
  </main>
</template>
