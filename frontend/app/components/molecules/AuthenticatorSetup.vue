<script setup lang="ts">
defineProps<{ enrollment: { qr: string; secret: string } }>()
</script>
<template>
  <div class="grid gap-3 text-sm">
    <p>Scanne den QR-Code mit deiner App und gib den angezeigten Code ein.</p>
    <img
      v-if="enrollment.qr.startsWith('data:image/')"
      :src="enrollment.qr"
      alt="QR-Code zur Einrichtung"
      class="mx-auto size-48 rounded-md bg-primary-foreground p-2"
    />
    <details>
      <summary class="cursor-pointer">Schlüssel manuell eingeben</summary>
      <code class="break-all">{{ enrollment.secret }}</code>
    </details>
  </div>
</template>
