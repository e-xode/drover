import { Channel, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { openUrl } from '@tauri-apps/plugin-opener'
import { i18n } from '../i18n'
import { base64ToBytes, bytesToBase64 } from '../shared/bytes'
import { createDictation } from './dictation'
import { createListening } from './listening'
import { createSpeech } from './speech'
import { createVoice } from './voice'

function onAndroid() {
  return /\bAndroid\b/.test(globalThis.navigator?.userAgent || '')
}

function watchMinimised(left) {
  if (onAndroid()) {
    return () => {}
  }
  const shell = getCurrentWindow()
  const watched = shell.onResized(async () => {
    try {
      if (await shell.isMinimized()) {
        left()
      }
    } catch (err) {
      console.error(err)
    }
  })
  return () => {
    watched.then((stop) => stop()).catch((err) => console.error(err))
  }
}

function approval(title) {
  return { title: i18n.global.t(title), subtitle: i18n.global.t('key.approveHint') }
}

export function createTauriBackend() {
  const listeners = new Map()
  const pending = new Map()
  let subscribed = null
  const opening = new Set()
  let closing = false

  function deliver(id, kind, payload) {
    const listener = listeners.get(id)
    if (listener) {
      listener[kind](payload)
      return
    }
    if (!opening.size) {
      return
    }
    if (!pending.has(id)) {
      pending.set(id, [])
    }
    pending.get(id).push([kind, payload])
  }

  function subscribe() {
    if (!subscribed) {
      subscribed = Promise.all([
        listen('terminal:data', (event) => deliver(event.payload.id, 'onData', base64ToBytes(event.payload.data))),
        listen('terminal:exit', (event) => deliver(event.payload.id, 'onExit', { lost: Boolean(event.payload.lost) }))
      ])
    }
    return subscribed
  }

  async function attach(machineId, tmuxName, cols, rows, handlers) {
    await subscribe()
    const id = await invoke('terminal_open', { machineId, tmuxName, cols, rows })
    listeners.set(id, handlers)
    for (const [kind, payload] of pending.get(id) || []) {
      handlers[kind](payload)
    }
    pending.delete(id)
    return {
      write: (bytes) => invoke('terminal_write', { id, data: bytesToBase64(bytes) }),
      resize: (nextCols, nextRows) => invoke('terminal_resize', { id, cols: nextCols, rows: nextRows }),
      close: () => closeTerminal(id)
    }
  }

  function closeTerminal(id) {
    listeners.delete(id)
    return invoke('terminal_close', { id })
  }

  const { forgetSheet, ...dictation } = createDictation(invoke, (onMessage) => new Channel(onMessage))
  return {
    openLink: (address) => openUrl(address),
    clipboardRead: () => (onAndroid() ? invoke('clipboard_read') : navigator.clipboard.readText()),
    keyStatus: () => invoke('key_status'),
    keyCreate: (passphrase, replaceUnreadable) =>
      invoke('key_create', { passphrase: passphrase || null, replaceUnreadable: Boolean(replaceUnreadable), approval: approval('key.approveProtect') }),
    keyUnlock: (passphrase) => invoke('key_unlock', { passphrase: passphrase || null, approval: approval('key.approveOpen') }),
    keyPick: () => invoke('key_pick'),
    keyPickDrop: () => invoke('key_pick_drop'),
    keyCandidates: () => invoke('key_candidates'),
    keyImport: ({ path, filePassphrase, passphrase, replace }) =>
      invoke('key_import', { path, filePassphrase: filePassphrase || null, passphrase: passphrase || null, replace, approval: approval('key.approveProtect') }),
    keyList: () => invoke('key_list'),
    keyAdd: ({ path, filePassphrase }) => invoke('key_add', { path, filePassphrase: filePassphrase || null, approval: approval('key.approveProtect') }),
    keyPreview: ({ path, filePassphrase }) => invoke('key_preview', { path, filePassphrase: filePassphrase || null }),
    keyRelease: (name) => invoke('key_release', { name }),
    machineTest: (test) => invoke('machine_test', { test, approval: approval('key.approveOpen') }),
    machineUpdate: (machineId, change) => invoke('machine_update', { machineId, change }),
    machineReconnect: (machineId) => invoke('machine_reconnect', { machineId }),
    machineCheck: (machineId) => invoke('machine_check', { machineId }),
    settingsGet: () => invoke('settings_get'),
    settingsLanguage: (language) => invoke('settings_language', { language }),
    themeGet: () => invoke('theme_get'),
    themeChoose: (name) => invoke('theme_choose', { name }),
    themeCustomize: (custom) => invoke('theme_customize', { custom }),
    machinesList: () => invoke('machines_list'),
    machineProbe: (host, port) => invoke('machine_probe', { host, port }),
    machineAdd: (machine) => invoke('machine_add', { machine }),
    localAvailable: () => invoke('local_available'),
    machineAddLocal: (label) => invoke('machine_add_local', { label }),
    machineRemove: (machineId) => invoke('machine_remove', { machineId }),
    machineTrustHostKey: (machineId, hostKey) => invoke('machine_trust_host_key', { machineId, hostKey }),
    imageUpload: (machineId, bytes) => invoke('image_upload', { machineId, data: bytesToBase64(bytes) }),
    ...createVoice(invoke, forgetSheet),
    ...createSpeech(invoke),
    watchMinimised,
    ...dictation,
    ...createListening(invoke, (onMessage) => new Channel(onMessage)),
    windowFullscreen: (on) => invoke('window_fullscreen', { on }),
    engineInstall: (machineId) => invoke('engine_install', { machineId }),
    engineUpdate: (machineId) => invoke('engine_update', { machineId }),
    hooksList: (machineId) => invoke('hooks_list', { machineId }),
    hookSet: (machineId, agent, installed) => invoke('hook_set', { machineId, agent, installed }),
    sessionsList: (machineId) => invoke('sessions_list', { machineId }),
    machineRename: (machineId, label) => invoke('machine_rename', { machineId, label }),
    sessionRename: (machineId, session, name) => invoke('session_rename', { machineId, session, name }),
    sessionDelete: (machineId, session) => invoke('session_delete', { machineId, session }),
    sessionHide: (machineId, session, hidden) => invoke('session_hide', { machineId, session, hidden }),
    machinesOrder: (ids) => invoke('machines_order', { ids }),
    machinesShare: () => invoke('machines_share'),
    machineRenameSeen: (machineId) => invoke('machine_rename_seen', { machineId }),
    sessionsOrder: (machineId, names) => invoke('sessions_order', { machineId, names }),
    tabsOrder: (machineId, session, names) => invoke('tabs_order', { machineId, session, names }),
    sessionCreate: (machineId, cols, rows) => invoke('session_create', { machineId, cols, rows }),
    tabCreate: (machineId, session, kind, fromTab, cols, rows) =>
      invoke('tab_create', { machineId, session, kind, fromTab: fromTab || null, cols, rows }),
    tabRename: (machineId, tmuxName, title) => invoke('tab_rename', { machineId, tmuxName, title }),
    tabKill: (machineId, tmuxName) => invoke('tab_kill', { machineId, tmuxName }),
    terminalOpen(...asked) {
      if (closing) {
        return new Promise(() => {})
      }
      const attempt = attach(...asked)
      opening.add(attempt)
      return attempt.finally(() => {
        opening.delete(attempt)
        if (!opening.size) {
          pending.clear()
        }
      })
    },
    async closeTerminals() {
      closing = true
      const known = [...listeners.keys()].map(closeTerminal)
      const late = [...opening].map((attempt) => attempt.then((terminal) => terminal.close()))
      const results = await Promise.allSettled([...known, ...late])
      results.filter((result) => result.status === 'rejected').forEach((result) => console.error(result.reason))
    }
  }
}
