<script setup>
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { createColumnResize } from '../shared/columnResize'
import { COLUMN_DEFAULT, COLUMN_MAX, COLUMN_MIN, columnDragging, readColumnWidth, widestColumn } from '../shared/columnWidth'
import { useNarrow } from '../shared/useNarrow'

const props = defineProps({
  column: { type: Function, required: true }
})
const { t } = useI18n()
const narrow = useNarrow()
const now = ref(COLUMN_DEFAULT)
const most = ref(COLUMN_MAX)
const resize = createColumnResize({ column: props.column, settled: measure })
let pointer = null

function measure() {
  const column = props.column()
  if (column && !narrow.value) {
    now.value = Math.round(column.getBoundingClientRect().width)
    most.value = widestColumn(column.parentElement.clientWidth)
  }
}

function place() {
  props.column().style.width = narrow.value ? '' : `${readColumnWidth()}px`
  measure()
}

function listen(on) {
  const change = on ? window.addEventListener : window.removeEventListener
  change.call(window, 'keydown', onEscape, true)
  change.call(window, 'blur', cancel)
}

function cancel() {
  resize.cancel()
  listen(false)
}

function onEscape(event) {
  if (event.key === 'Escape') {
    resize.key(event)
    listen(false)
  }
}

function onPointerDown(event) {
  if (event.button !== 0 || !event.isPrimary) {
    return
  }
  event.preventDefault()
  pointer = event.pointerId
  event.currentTarget.setPointerCapture(pointer)
  resize.down(event)
  listen(true)
}

function onPointerMove(event) {
  if (event.pointerId === pointer) {
    resize.move(event)
  }
}

function onPointerUp(event) {
  if (event.pointerId === pointer) {
    resize.up()
    listen(false)
  }
}

function onPointerLost(event) {
  if (event.pointerId === pointer) {
    cancel()
  }
}

watch(narrow, () => {
  cancel()
  place()
})

onMounted(place)
onBeforeUnmount(cancel)
</script>

<template>
  <div
    class="column-edge"
    :class="{ 'column-edge--dragging': columnDragging }"
    role="separator"
    tabindex="0"
    aria-orientation="vertical"
    :aria-label="t('sessions.columnWidth')"
    :aria-valuenow="now"
    :aria-valuemin="COLUMN_MIN"
    :aria-valuemax="most"
    @focus="measure"
    @keydown="resize.key($event)"
    @dblclick="resize.reset()"
    @pointerdown="onPointerDown"
    @pointermove="onPointerMove"
    @pointerup="onPointerUp"
    @pointercancel="onPointerLost"
    @lostpointercapture="onPointerLost"
  ></div>
</template>

<style lang="scss" scoped src="./ColumnEdge.scss"></style>
