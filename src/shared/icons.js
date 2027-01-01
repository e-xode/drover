const STONES = ['M3.5 12.7a4.5 1.8 0 1 0 9 0a4.5 1.8 0 1 0-9 0', 'M5 8.8a3 1.5 0 1 0 6 0a3 1.5 0 1 0-6 0']
const TOP_STONE = 'M6.1 3.5a1.9 1.9 0 1 0 3.8 0a1.9 1.9 0 1 0-3.8 0'
const ALERT = ['M8.3 2.4c3.5 0 5.9 2.2 5.9 5.3c0 3.4-2.7 5.9-6.3 5.9c-3.6 0-6.1-2.1-6.1-5.2c0-3.6 2.9-6 6.5-6z', 'M8 5.4v3.2']
const ALERT_DOT = 'M8 10.9h.01'
const SPROUT = ['M4.5 14.2h7', 'M8 14.2V8', 'M8 9.6C8 7 6 5.4 2.8 5.4C2.8 8 4.8 9.6 8 9.6z', 'M8 8C8 4.6 10 2.4 13.4 2.4C13.4 5.8 11.4 8 8 8z']

export const PATHS = {
  chevron: 'M4 6l4 4 4-4',
  plus: 'M8 3v10M3 8h10',
  send: 'M8 13V3M3.8 7.2L8 3l4.2 4.2',
  play: 'M4.8 2.8l8 5.2-8 5.2z',
  copy: 'M5.5 5.5h8v8h-8zM10.5 5.5v-3h-8v8h3',
  check: 'M3 8.4l3.3 3.3L13 5',
  mic: 'M6 4.5a2 2 0 0 1 4 0v3a2 2 0 0 1-4 0zM3.8 7.6a4.2 4.2 0 0 0 8.4 0M8 11.8v1.9',
  keyboard: 'M2.6 4h10.8a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H2.6a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM4.2 6.6h.01M6.7 6.6h.01M9.3 6.6h.01M11.8 6.6h.01M5 9.5h6',
  close: 'M4 4l8 8M12 4l-8 8',
  edit: 'M3 13l.8-3 6.9-6.9a1.55 1.55 0 0 1 2.2 2.2L6 12.2zM9.6 4.2l2.2 2.2',
  trash: 'M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.5 8.5h6l.5-8.5M6.8 7v3.5M9.2 7v3.5',
  menu: 'M2.5 4h11M2.5 8h11M2.5 12h11',
  settings:
    'M6.57 3.84L7.08 2.17L8.92 2.17L9.43 3.84L10.89 4.68L12.59 4.29L13.51 5.89L12.32 7.16L12.32 8.84L13.51 10.11L12.59 11.71L10.89 11.32L9.43 12.16L8.92 13.83L7.08 13.83L6.57 12.16L5.11 11.32L3.41 11.71L2.49 10.11L3.68 8.84L3.68 7.16L2.49 5.89L3.41 4.29L5.11 4.68zM6.2 8a1.8 1.8 0 1 0 3.6 0a1.8 1.8 0 1 0-3.6 0',
  out: 'M7 3.5H3.5v9h9V9M9.5 3h3.5v3.5M13 3L7.5 8.5',
  retry: 'M12.8 8a4.8 4.8 0 1 1-1.5-3.5M11.8 2.2v2.6H9.2',
  expand: 'M2.5 6V2.5H6M10 2.5h3.5V6M2.5 10v3.5H6M13.5 10v3.5H10',
  hide: 'M3 3v10.4M13 3v10.4M3 5.4h10M3 11h10M3 11L13 5.4',
  show: 'M3 3v10.4M13 3v10.4M3 5.4l5.4 1.8v5.6L3 11',
  quiet: 'M4.3 11.3V7.6a3.7 3.7 0 0 1 5.6-3.2M11.7 7.9v3.4l1 1.3H5.6M6.8 13.7a1.3 1.3 0 0 0 2.4 0M2.8 13.4L13.2 2.6',
  collapse: 'M6 2.5V6H2.5M10 2.5V6h3.5M6 13.5V10H2.5M10 13.5V10h3.5',
  waiting: STONES.join(''),
  done: SPROUT.join(''),
  failed: [...ALERT, ALERT_DOT].join('')
}

export const FILLED = {
  waiting: TOP_STONE,
  stop: 'M3.5 3.5h9v9h-9z'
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

const HORNS = 'M8 8.4C4.2 8.4 1.2 5.7 1.7 1C2.8 4 4.9 5 8 5C11.1 5 13.2 4 14.3 1C14.8 5.7 11.8 8.4 8 8.4z'
const PROMPT = [
  'M5.77 9.79L8.12 11.64A0.84 0.84 0 0 1 7.08 12.96L4.73 11.11A0.84 0.84 0 0 1 5.77 9.79z',
  'M8.11 12.96L5.76 14.78A0.84 0.84 0 0 1 4.74 13.46L7.09 11.64A0.84 0.84 0 0 1 8.11 12.96z',
  'M8.92 13.28L11.25 13.28A0.84 0.84 0 0 1 11.25 14.96L8.92 14.96A0.84 0.84 0 0 1 8.92 13.28z'
]

export const LIT = {
  working: PEBBLES
}

export const PARTS = {
  working: PEBBLES,
  mark: [HORNS, PROMPT.join('')],
  loading: [HORNS, ...PROMPT]
}
