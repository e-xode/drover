<script setup>
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { keySetupTitle } from '../shared/keys'
import { fleet } from '../stores/fleet'
import KeySetup from './KeySetup.vue'
import PrivacyDialog from './PrivacyDialog.vue'

const { t } = useI18n()
const mode = ref('form')
const privacy = ref(false)
</script>

<template>
  <main class="key-gate">
    <div class="key-gate__card">
      <h1 class="key-gate__title">{{ t(keySetupTitle(fleet.key.state, mode)) }}</h1>
      <KeySetup v-model:mode="mode" gate />
    </div>
    <button class="button button--ghost" type="button" @click="privacy = true">{{ t('privacy.open') }}</button>
    <PrivacyDialog v-if="privacy" @close="privacy = false" />
  </main>
</template>

<style lang="scss" scoped src="./KeyGate.scss"></style>
