<script setup>
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import BaseDialog from './BaseDialog.vue'

const emit = defineEmits(['close'])
const { t } = useI18n()
const texts = ref(null)
const failed = ref(false)

async function read() {
  try {
    const [drover, components] = await Promise.all([import('../../LICENSE?raw'), import('../../THIRD_PARTY_NOTICES.txt?raw')])
    texts.value = { drover: drover.default, components: components.default }
  } catch (err) {
    console.error(err)
    failed.value = true
  }
}

onMounted(read)
</script>

<template>
  <BaseDialog :title="t('about.licencesTitle')" @close="emit('close')">
    <p v-if="failed" class="error-text" role="alert">{{ t('about.licencesFailed') }}</p>
    <p v-else-if="!texts" class="muted">{{ t('about.licencesLoading') }}</p>
    <template v-else>
      <h3 class="licences__heading">{{ t('app.name') }}</h3>
      <pre class="licences__text">{{ texts.drover }}</pre>
      <h3 class="licences__heading">{{ t('about.components') }}</h3>
      <pre class="licences__text">{{ texts.components }}</pre>
    </template>
  </BaseDialog>
</template>

<style lang="scss" scoped src="./LicencesDialog.scss"></style>
