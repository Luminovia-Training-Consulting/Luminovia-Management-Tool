<script setup lang="ts">
import { useHead } from '#imports'
import AccountPasswordForm from '~/components/templates/AccountPasswordForm.vue'

definePageMeta({ path: '/auth/password' })
useHead({ title: 'Passwort ändern' })
</script>

<template>
  <AccountPasswordForm />
</template>
