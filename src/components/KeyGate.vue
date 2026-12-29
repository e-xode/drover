<script setup>
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { keySetupTitle, keyStanding } from '../shared/keys'
import { actions, fleet } from '../stores/fleet'
import GateCard from './GateCard.vue'
import KeySetup from './KeySetup.vue'
import PrivacyDialog from './PrivacyDialog.vue'

const emit = defineEmits(['try-demo'])
const { t } = useI18n()
const mode = ref('form')
const privacy = ref(false)
const title = computed(() => keySetupTitle(fleet.key.state, mode.value, { offer: true, keyError: fleet.keyError, key: fleet.key }))
const noMachine = ref(false)
const offersDemo = computed(() => noMachine.value && mode.value === 'form' && keyStanding(fleet.key, fleet.keyError) === 'none')
onMounted(async () => {
  noMachine.value = await actions.hasNoMachine()
})
</script>

<template>
  <GateCard :title="t(title)">
    <KeySetup v-model:mode="mode" gate />
    <button v-if="offersDemo" class="button button--link key-gate__demo" type="button" @click="emit('try-demo')">{{ t('demo.try') }}</button>
    <template #below>
      <button class="button button--ghost" type="button" @click="privacy = true">{{ t('privacy.open') }}</button>
      <PrivacyDialog v-if="privacy" @close="privacy = false" />
    </template>
  </GateCard>
</template>

<style lang="scss" scoped src="./KeyGate.scss"></style>
