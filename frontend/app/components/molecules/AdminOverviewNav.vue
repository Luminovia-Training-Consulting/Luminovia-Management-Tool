<script setup lang="ts">
import { computed } from 'vue'
import SectionNav, { type SectionNavItem } from '~/components/molecules/SectionNav.vue'
const props = defineProps<{ canCreateManagement: boolean }>()
const items = computed<SectionNavItem[]>(() => [
  {
    key: 'audit',
    label: 'Verwaltungslog',
    to: '/administration/audit',
    icon: 'i-lucide-history',
    tone: 'lilac',
  },
  ...(props.canCreateManagement
    ? [
        {
          key: 'mail',
          label: 'E-Mail und Zustellung',
          to: '/administration/mail',
          icon: 'i-lucide-mail',
          tone: 'peach' as const,
        },
        {
          key: 'access',
          label: 'Supportzugriff',
          to: '/support/access',
          icon: 'i-lucide-life-buoy',
          tone: 'mint' as const,
        },
      ]
    : []),
])
</script>
<template>
  <SectionNav label="Akademie verwalten" :items="items" />
</template>
