function end(box) {
  return box.start + box.size
}

function middle(box) {
  return box.start + box.size / 2
}

export function clampOffset(boxes, from, offset) {
  const item = boxes[from]
  return Math.min(Math.max(offset, boxes[0].start - item.start), end(boxes[boxes.length - 1]) - end(item))
}

export function targetIndex(boxes, from, offset) {
  const item = boxes[from]
  if (offset > 0) {
    const lead = end(item) + offset
    return boxes.reduce((to, box, index) => (index > from && lead > middle(box) ? index : to), from)
  }
  const lead = item.start + offset
  const passed = boxes.findIndex((box, index) => index < from && lead < middle(box))
  return passed === -1 ? from : passed
}

function spacing(boxes) {
  return boxes.length > 1 ? boxes[1].start - end(boxes[0]) : 0
}

export function shiftOf(boxes, from, to, index) {
  const step = boxes[from].size + spacing(boxes)
  if (index > from && index <= to) {
    return -step
  }
  return index < from && index >= to ? step : 0
}

export function slotStart(boxes, from, to) {
  return to > from ? end(boxes[to]) - boxes[from].size : boxes[to].start
}

export function movedTo(ids, from, to) {
  const next = [...ids]
  next.splice(to, 0, ...next.splice(from, 1))
  return next
}

export function edgeSpeed(pointer, start, end, zone, top) {
  if (pointer < start + zone) {
    return -top * Math.min(1, (start + zone - pointer) / zone)
  }
  return pointer > end - zone ? top * Math.min(1, (pointer - end + zone) / zone) : 0
}
