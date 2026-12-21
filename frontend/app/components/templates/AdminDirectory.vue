<script setup lang="ts">
import { computed } from 'vue'
import { useRoute, useRouter } from '#app'
import { ChevronRight } from 'lucide-vue-next'
import Card from '~/components/ui/Card.vue'
import Button from '~/components/ui/Button.vue'
import AsyncState from '~/components/molecules/AsyncState.vue'
import { adminLinks, areas, type AdminContext } from '~/lib/admin'
import { useInstallation } from '~/composables/useInstallation'
const { capabilities } = useInstallation()
const props = defineProps<{ ctx: AdminContext }>()
const route = useRoute()
const routes = new Set(
  useRouter()
    .getRoutes()
    .map((row) => row.path),
)
const sections = computed(() => {
  const links = adminLinks(props.ctx.roles, props.ctx.permissions).filter(
    (link) => routes.has(link.to) && (link.to !== '/workbench' || capabilities.value?.lms),
  )
  return Object.entries(areas)
    .filter(([id]) => route.path === '/admin' || route.path === '/admin/' + id)
    .map(([id, title]) => ({ id, title, links: links.filter((link) => link.area === id) }))
    .filter((item) => item.links.length)
})
</script>
<template>
  <AsyncState v-if="!sections.length" state="denied" />
  <div v-else class="grid min-w-0 gap-4">
    <h2 class="text-xl font-semibold">Verwaltung</h2>
    <div class="grid min-w-0 items-start gap-4 md:grid-cols-2 xl:grid-cols-3">
      <Card v-for="group in sections" :key="group.id" class="grid min-w-0 gap-3 p-4">
        <h3 class="font-semibold">{{ group.title }}</h3>
        <ul class="divide-y">
          <li v-for="link in group.links" :key="link.to">
            <Button
              as-child
              variant="ghost"
              class="h-auto w-full justify-between px-1 py-3 text-left whitespace-normal"
            >
              <NuxtLink :to="link.to"
                ><span class="wrap-anywhere">{{ link.title }}</span
                ><ChevronRight aria-hidden="true" class="shrink-0"
              /></NuxtLink>
            </Button>
          </li>
        </ul>
      </Card>
    </div>
  </div>
</template>
