<script setup>
import { useI18n } from 'vue-i18n'

const emit = defineEmits(['leave'])
const { t } = useI18n()
</script>

<template>
  <div class="demo-banner">
    <span role="status">{{ t('demo.banner') }}</span>
    <button class="button button--link demo-banner__leave" type="button" @click="emit('leave')">{{ t('demo.leave') }}</button>
  </div>
</template>

<style lang="scss" scoped src="./DemoBanner.scss"></style>
