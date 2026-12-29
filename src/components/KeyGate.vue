<script setup>
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { keySetupTitle } from '../shared/keys'
import { fleet } from '../stores/fleet'
import GateCard from './GateCard.vue'
import KeySetup from './KeySetup.vue'
import PrivacyDialog from './PrivacyDialog.vue'

const { t } = useI18n()
const mode = ref('form')
const privacy = ref(false)
const title = computed(() => keySetupTitle(fleet.key.state, mode.value, { offer: true, keyError: fleet.keyError, key: fleet.key }))
</script>

<template>
  <GateCard :title="t(title)">
    <KeySetup v-model:mode="mode" gate />
    <template #below>
      <button class="button button--ghost" type="button" @click="privacy = true">{{ t('privacy.open') }}</button>
      <PrivacyDialog v-if="privacy" @close="privacy = false" />
    </template>
  </GateCard>
</template>
