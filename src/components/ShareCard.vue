<script setup>
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { asksToShare } from '../shared/sharing'
import { actions, fleet } from '../stores/fleet'
import AppIcon from './AppIcon.vue'

const { t } = useI18n()
const failure = ref('')
const shown = computed(() => asksToShare(fleet) || Boolean(failure.value))
const busy = ref(false)

function close() {
  failure.value = ''
  actions.dismissShare()
}

async function share() {
  busy.value = true
  failure.value = ''
  try {
    await actions.shareMachines()
  } catch (err) {
    console.error(err)
    failure.value = errorKey(err)
  }
  busy.value = false
}
</script>

<template>
  <div v-if="shown" class="share-card">
    <div class="share-card__head">
      <p class="share-card__text">{{ t('machines.shareText') }}</p>
      <button class="button button--ghost button--icon" type="button" :data-tip="t('common.close')" :aria-label="t('common.close')" @click="close"><AppIcon name="close" /></button>
    </div>
    <button class="button share-card__share" type="button" :disabled="busy" @click="share">{{ t('machines.share') }}</button>
    <p v-if="failure" class="error-text share-card__failure" role="alert">{{ t(failure) }}</p>
  </div>
</template>

<style lang="scss" scoped src="./ShareCard.scss"></style>
