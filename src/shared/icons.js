const STONES = ['M3.5 12.7a4.5 1.8 0 1 0 9 0a4.5 1.8 0 1 0-9 0', 'M5 8.8a3 1.5 0 1 0 6 0a3 1.5 0 1 0-6 0']
const TOP_STONE = 'M6.1 3.5a1.9 1.9 0 1 0 3.8 0a1.9 1.9 0 1 0-3.8 0'
const ALERT = ['M8.3 2.4c3.5 0 5.9 2.2 5.9 5.3c0 3.4-2.7 5.9-6.3 5.9c-3.6 0-6.1-2.1-6.1-5.2c0-3.6 2.9-6 6.5-6z', 'M8 5.4v3.2']
const ALERT_DOT = 'M8 10.9h.01'
const SPROUT = ['M4.5 14.2h7', 'M8 14.2V8', 'M8 9.6C8 7 6 5.4 2.8 5.4C2.8 8 4.8 9.6 8 9.6z', 'M8 8C8 4.6 10 2.4 13.4 2.4C13.4 5.8 11.4 8 8 8z']

export const PATHS = {
  chevron: 'M4 6l4 4 4-4',
  plus: 'M8 3v10M3 8h10',
  mic: 'M6 4.5a2 2 0 0 1 4 0v3a2 2 0 0 1-4 0zM3.8 7.6a4.2 4.2 0 0 0 8.4 0M8 11.8v1.9',
  send: 'M8 13V3.5M4.2 7.3L8 3.5l3.8 3.8',
  keyboard: 'M2.6 4h10.8a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H2.6a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM4.2 6.6h.01M6.7 6.6h.01M9.3 6.6h.01M11.8 6.6h.01M5 9.5h6',
  close: 'M4 4l8 8M12 4l-8 8',
  edit: 'M3 13l.8-3 6.9-6.9a1.55 1.55 0 0 1 2.2 2.2L6 12.2zM9.6 4.2l2.2 2.2',
  trash: 'M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.5 8.5h6l.5-8.5M6.8 7v3.5M9.2 7v3.5',
  menu: 'M2.5 4h11M2.5 8h11M2.5 12h11',
  grip: 'M6 4h.01M10 4h.01M6 8h.01M10 8h.01M6 12h.01M10 12h.01',
  settings:
    'M6.57 3.84L7.08 2.17L8.92 2.17L9.43 3.84L10.89 4.68L12.59 4.29L13.51 5.89L12.32 7.16L12.32 8.84L13.51 10.11L12.59 11.71L10.89 11.32L9.43 12.16L8.92 13.83L7.08 13.83L6.57 12.16L5.11 11.32L3.41 11.71L2.49 10.11L3.68 8.84L3.68 7.16L2.49 5.89L3.41 4.29L5.11 4.68zM6.2 8a1.8 1.8 0 1 0 3.6 0a1.8 1.8 0 1 0-3.6 0',
  out: 'M7 3.5H3.5v9h9V9M9.5 3h3.5v3.5M13 3L7.5 8.5',
  retry: 'M12.8 8a4.8 4.8 0 1 1-1.5-3.5M11.8 2.2v2.6H9.2',
  expand: 'M2.5 6V2.5H6M10 2.5h3.5V6M2.5 10v3.5H6M13.5 10v3.5H10',
  hide: 'M2 6.2c1.5 2.7 3.5 4 6 4s4.5-1.3 6-4M3.9 9l-1.4 1.9M8 10.2v2.3M12.1 9l1.4 1.9',
  show: 'M2.2 8c1.5-2.6 3.4-3.9 5.8-3.9s4.3 1.3 5.8 3.9c-1.5 2.6-3.4 3.9-5.8 3.9S3.7 10.6 2.2 8zM6.3 8a1.7 1.7 0 1 0 3.4 0a1.7 1.7 0 1 0-3.4 0',
  quiet: 'M4.3 11.3V7.6a3.7 3.7 0 0 1 5.6-3.2M11.7 7.9v3.4l1 1.3H5.6M6.8 13.7a1.3 1.3 0 0 0 2.4 0M2.8 13.4L13.2 2.6',
  collapse: 'M6 2.5V6H2.5M10 2.5V6h3.5M6 13.5V10H2.5M10 13.5V10h3.5',
  waiting: STONES.join(''),
  done: SPROUT.join(''),
  failed: [...ALERT, ALERT_DOT].join('')
}

export const FILLED = {
  waiting: TOP_STONE,
  stop: 'M4 4h8v8H4z'
}

export const INKS = {
  waiting: STONES,
  failed: ALERT,
  done: SPROUT
}

export const SPOTS = {
  waiting: TOP_STONE,
  failed: ALERT_DOT
}

const PEBBLES = [
  'M2.2 11.5a1.3 1.3 0 1 0 2.6 0a1.3 1.3 0 1 0-2.6 0',
  'M5.7 8.5a1.8 1.8 0 1 0 3.6 0a1.8 1.8 0 1 0-3.6 0',
  'M9.7 5a2.3 2.3 0 1 0 4.6 0a2.3 2.3 0 1 0-4.6 0'
]

function line(top) {
  return `M7.6 ${top}h4.9a1 1 0 0 1 1 1v.6a1 1 0 0 1-1 1h-4.9a1 1 0 0 1-1-1v-.6a1 1 0 0 1 1-1z`
}

const MARK = ['M3.5 3h.6a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1h-.6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z', line(3), line(6.7), line(10.4)]

export const LIT = {
  working: PEBBLES
}

export const PARTS = {
  working: PEBBLES,
  mark: MARK,
  loading: MARK
}
