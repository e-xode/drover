import { reactive } from 'vue'

export const frameSize = reactive({ cols: 0, rows: 0 })

export function rememberFrameSize(cols, rows) {
  frameSize.cols = cols
  frameSize.rows = rows
}
