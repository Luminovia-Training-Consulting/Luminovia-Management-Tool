<script setup lang="ts">
import { RouterLink } from 'vue-router'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
</script>

<template>
  <div class="grid gap-4 md:grid-cols-3">
    <Card class="grid content-between gap-3">
      <div class="space-y-1">
        <h2 class="text-base font-semibold">API-Dokumentation</h2>
        <p class="text-sm text-muted-foreground">
          Interaktive Übersicht zum Durchsuchen und Testen freigegebener Operationen mit deinem Konto.
        </p>
      </div>
      <Button as-child>
        <RouterLink to="/api/docs">Dokumentation öffnen</RouterLink>
      </Button>
    </Card>
    <Card class="grid content-between gap-3">
      <div class="space-y-1">
        <h2 class="text-base font-semibold">Swagger UI</h2>
        <p class="text-sm text-muted-foreground">
          Schreibgeschützte Referenz für Parameter, Anfragekörper und Antwortformate.
        </p>
      </div>
      <Button variant="outline" as-child>
        <RouterLink to="/api/swagger">Referenz öffnen</RouterLink>
      </Button>
    </Card>
    <Card class="grid content-between gap-3">
      <div class="space-y-1">
        <h2 class="text-base font-semibold">OpenAPI JSON</h2>
        <p class="text-sm text-muted-foreground">
          Lade die vollständige OpenAPI-3.x-Spezifikation für deine Werkzeuge herunter.
        </p>
      </div>
      <Button variant="outline" as-child>
        <a href="/api/openapi.json" download>Spezifikation laden</a>
      </Button>
    </Card>
  </div>
</template>
