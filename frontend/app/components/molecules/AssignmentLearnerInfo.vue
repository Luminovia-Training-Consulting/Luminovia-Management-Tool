<script setup lang="ts">
import PortalDisclosure from '~/components/atoms/PortalDisclosure.vue'
import type { Task } from '~/lib/course-assignments'

defineProps<{
  team?: Task['teams'][number]
  rubric: Task['rubric']
}>()
</script>

<template>
  <div v-if="team" role="status" class="grid gap-1 rounded-lg border bg-muted p-3 text-xs">
    <strong>Team {{ team.title }}</strong>
    <span>Dein Team teilt sich die Abgaben und Rückmeldungen.</span>
    <span v-if="team.max_attempts != null"> Maximale Versuche für das Team: {{ team.max_attempts }} </span>
  </div>

  <PortalDisclosure v-if="rubric.length" trigger-class="font-semibold" label="Bewertungsraster">
    <ul class="mt-2 grid gap-2">
      <li v-for="criterion in rubric" :key="criterion.label" class="grid gap-1">
        <strong>{{ criterion.label }}</strong>
        <ul class="grid gap-0.5 pl-4 text-xs text-muted-foreground">
          <li v-for="level in criterion.levels" :key="level.points">
            {{ level.label }} · {{ level.points }} Punkte
          </li>
        </ul>
      </li>
    </ul>
  </PortalDisclosure>
</template>
