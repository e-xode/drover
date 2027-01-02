<script setup>
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { serverLines } from '../shared/serverLines'
import { hostOf } from '../shared/voice'
import SettingLink from './SettingLink.vue'

const props = defineProps({
  name: { type: String, required: true },
  opens: { type: String, required: true },
  address: { type: String, required: true },
  hasKey: { type: Boolean, required: true },
  testState: { type: String, required: true },
  sent: { type: String, required: true }
})
const emit = defineEmits(['open'])
const { t } = useI18n()
const host = computed(() => (props.address ? hostOf(props.address) : ''))
const lines = computed(() => serverLines(props, props.testState, props.sent))
</script>

<template>
  <SettingLink :name="name" :value="host" :opens="opens" @open="emit('open')">
    <template #about>
      <span v-for="line in lines" :key="line.text" class="server-link__line" :class="{ 'server-link__line--failed': line.failed }">{{ t(line.text) }}</span>
    </template>
  </SettingLink>
</template>

<style lang="scss" scoped src="./ServerLink.scss"></style>
