<script setup lang="ts">
defineProps<{ beforeSave?: () => void; onFinish?: () => void }>();
defineEmits<{ save: [] }>();
</script>

<template><button @click="$emit('save')">Save</button></template>
