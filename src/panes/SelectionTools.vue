<script setup>
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { barPlace } from './barPlace'

const SIDES = ['start', 'end']

const props = defineProps({
  view: { type: Object, required: true }
})
const emit = defineEmits(['copy', 'paste', 'grab', 'drag', 'drop'])
const { t } = useI18n()
const bar = ref(null)
const handles = ref([])
const dragged = ref('')

const sizes = computed(() => ({
  bar: bar.value?.offsetHeight ?? 0,
  handle: props.view.pasteOnly ? 0 : (handles.value[0]?.offsetHeight ?? 0) / 2
}))

const barStyle = computed(() => {
  const { y, along } = barPlace(props.view, sizes.value)
  return { top: `${y}px`, left: `${along * 100}%`, transform: `translateX(${-along * 100}%)` }
})

function labelOf(side) {
  return t(side === 'start' ? 'terminal.selectionStart' : 'terminal.selectionEnd')
}

function pointsBack(side) {
  const place = props.view[side]
  const room = (handles.value[0]?.offsetWidth ?? 0) / 2
  if (!place) {
    return side === 'start'
  }
  return side === 'start' ? place.x >= room : place.x > props.view.width - room
}

function handleStyle(side) {
  const place = props.view[side]
  return place ? { left: `${place.x}px`, top: `${place.y}px` } : { visibility: 'hidden' }
}

function grab(side, event) {
  event.currentTarget.setPointerCapture(event.pointerId)
  dragged.value = side
  emit('grab', side, event.clientX, event.clientY)
}

function drag(event) {
  if (dragged.value) {
    emit('drag', event.clientX, event.clientY)
  }
}

function drop() {
  dragged.value = ''
  emit('drop')
}
</script>

<template>
  <div class="selection-tools">
    <template v-if="!view.pasteOnly">
      <button
        v-for="side in SIDES"
        :key="side"
        ref="handles"
        type="button"
        class="selection-tools__handle"
        :class="pointsBack(side) ? 'selection-tools__handle--back' : 'selection-tools__handle--forward'"
        :style="handleStyle(side)"
        :aria-label="labelOf(side)"
        @pointerdown.prevent="grab(side, $event)"
        @pointermove="drag"
        @pointerup="drop"
        @pointercancel="drop"
        @contextmenu.prevent
      ></button>
    </template>
    <div ref="bar" class="selection-tools__bar" role="toolbar" :style="barStyle" @pointerdown.prevent @contextmenu.prevent>
      <button v-if="!view.pasteOnly" class="selection-tools__action" type="button" @click="emit('copy')">{{ t('common.copy') }}</button>
      <button class="selection-tools__action" type="button" @click="emit('paste')">{{ t('terminal.paste') }}</button>
    </div>
  </div>
</template>

<style lang="scss" scoped src="./SelectionTools.scss"></style>
