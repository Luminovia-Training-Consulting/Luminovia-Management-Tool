<script setup lang="ts">
import { computed } from 'vue'
import { History, LifeBuoy, Mail } from 'lucide-vue-next'
import SectionNav, { type SectionNavItem } from '~/components/molecules/SectionNav.vue'
const props = defineProps<{ canCreateManagement: boolean }>()
const items = computed<SectionNavItem[]>(() => [
  { key: 'audit', label: 'Verwaltungslog', to: '/administration/audit', icon: History, tone: 'lilac' },
  ...(props.canCreateManagement
    ? [
        {
          key: 'mail',
          label: 'E-Mail und Zustellung',
          to: '/administration/mail',
          icon: Mail,
          tone: 'peach' as const,
        },
        {
          key: 'access',
          label: 'Supportzugriff',
          to: '/support/access',
          icon: LifeBuoy,
          tone: 'mint' as const,
        },
      ]
    : []),
])
</script>
<template>
  <SectionNav label="Akademie verwalten" :items="items" />
</template>
