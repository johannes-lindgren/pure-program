<script setup lang="ts">
defineSlots<{ default: (user: { name: string; nickname?: string }) => unknown }>();
</script>

<template><slot name="default" :name="'Ada'" /></template>
