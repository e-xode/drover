<script setup>
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { compareFingerprint } from '../shared/fingerprint'
import CopyField from './CopyField.vue'

const props = defineProps({
  presented: { type: Object, required: true }
})
const pasted = defineModel('pasted', { type: String, required: true })
const { t } = useI18n()
const verdict = computed(() => compareFingerprint(pasted.value, props.presented.fingerprint))
</script>

<template>
  <div class="host-key-check">
    <p class="host-key-check__step">{{ t('machines.identityRun') }}</p>
    <CopyField :value="presented.checkCommand" />
    <label class="field">
      <span class="host-key-check__step">{{ t('machines.identityPaste') }}</span>
      <input v-model="pasted" class="field__input host-key-check__paste" autocapitalize="off" autocorrect="off" spellcheck="false" />
    </label>
    <p v-if="verdict === 'same'" class="host-key-check__same" role="status">{{ t('machines.identitySame') }}</p>
    <p v-else-if="verdict === 'different'" class="error-text" role="alert">{{ t('machines.identityDifferent') }}</p>
    <p v-else-if="verdict === 'unreadable'" class="muted" role="status">{{ t('machines.identityUnreadable') }}</p>
    <p class="muted host-key-check__by-eye">{{ t('machines.identityByEye') }}</p>
    <code class="code-block">{{ presented.fingerprint }}</code>
  </div>
</template>

<style lang="scss" scoped src="./HostKeyCheck.scss"></style>
