<script setup>
import { useI18n } from 'vue-i18n'
import AppIcon from './AppIcon.vue'
import StateMark from './StateMark.vue'

defineProps({
  rows: { type: Array, required: true },
  closable: { type: Boolean, default: true },
  addable: { type: Boolean, default: true }
})
const emit = defineEmits(['select', 'close', 'add', 'dismiss'])
const { t } = useI18n()
</script>

<template>
  <div class="tab-list" @keydown.esc="emit('dismiss')">
    <div class="tab-list__veil" aria-hidden="true" @click="emit('dismiss')"></div>
    <ul class="tab-list__rows scroll-edge">
      <li v-for="row in rows" :key="row.id" class="tab-list__row" :class="{ 'tab-list__row--active': row.active }">
        <button class="tab-list__select" type="button" :aria-current="row.active || undefined" @click="emit('select', row.id)">
          <span class="tab-list__mark">
            <StateMark v-if="row.state" :name="row.state" :label-key="row.stateLabelKey" :finished="row.finished" />
          </span>
          <span class="tab-list__name">{{ row.label }}</span>
          <span v-if="row.state" class="tab-list__state" :class="`tab-list__state--${row.state}`" aria-hidden="true">{{ t(row.stateLabelKey) }}</span>
        </button>
        <button class="tab-list__close" type="button" :disabled="!closable" :data-tip="t('sessions.closeTab')" :aria-label="t('sessions.closeTab')" @click="emit('close', row.id)">
          <AppIcon name="close" />
        </button>
      </li>
      <li class="tab-list__row">
        <button class="tab-list__add" type="button" :disabled="!addable" @click="emit('add')">
          <span class="tab-list__mark"><AppIcon name="plus" /></span>
          <span class="tab-list__name">{{ t('sessions.newTab') }}</span>
        </button>
      </li>
    </ul>
  </div>
</template>

<style lang="scss" scoped src="./TabList.scss"></style>
