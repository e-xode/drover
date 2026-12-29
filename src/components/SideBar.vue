<script setup>
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { machineKeyNeed } from '../shared/keys'
import { isOffline } from '../shared/link'
import { suggestSessionName } from '../shared/names'
import { moved } from '../shared/order'
import { machineState, sessionState } from '../shared/states'
import { useDragOrder } from '../shared/useDragOrder'
import { actions, fleet } from '../stores/fleet'
import AppIcon from './AppIcon.vue'
import InlineRename from './InlineRename.vue'
import StateMark from './StateMark.vue'

defineProps({
  canFullscreen: { type: Boolean, default: false },
  fullscreen: { type: Boolean, default: false }
})
const emit = defineEmits(['add-machine', 'open-settings', 'review-host-key', 'edit-machine', 'set-up-key', 'navigate', 'toggle-fullscreen'])
const { t, te } = useI18n()
const renaming = ref(null)
const failure = ref(null)
const creating = ref(null)
const settingsButton = ref(null)
const MACHINES = 'machines'
const SESSIONS = 'sessions:'
const { drag, press, forgetDrag, filterClick } = useDragOrder(drop)

function drop({ group, id, targetId, after }) {
  if (group === MACHINES) {
    const ids = moved(fleet.machines.map((machine) => machine.id), id, targetId, after)
    return ids && attempt(id, () => actions.orderMachines(ids))
  }
  const machineId = group.slice(SESSIONS.length)
  const names = moved((fleet.sessions[machineId] || []).map((session) => session.name), id, targetId, after)
  return names && attempt(machineId, () => actions.orderSessions(machineId, names))
}

function isCollapsed(machineId) {
  return fleet.collapsed.includes(machineId)
}

function setCollapsed(machineId, value) {
  actions.fold(machineId, value)
}

function unfold(machineId) {
  setCollapsed(machineId, false)
}

function focusSettings() {
  settingsButton.value?.focus()
}

defineExpose({ unfold, focusSettings })

function sessionsOf(machineId) {
  return fleet.sessions[machineId] || []
}

function sessionCount(machineId) {
  const count = sessionsOf(machineId).length
  return t('sessions.count', { count }, count)
}

function tabCount(session) {
  return t('sessions.tabs', { count: session.tabs.length }, session.tabs.length)
}

function dragClasses(group, id) {
  if (drag.value?.group !== group) {
    return null
  }
  const target = drag.value.targetId === id && drag.value.id !== id
  return { 'is-dragged': drag.value.id === id, 'is-before': target && !drag.value.after, 'is-after': target && drag.value.after }
}

function startRename(machineId, session = '') {
  failure.value = null
  renaming.value = { machineId, session }
}

function isRenaming(machineId, session = '') {
  return renaming.value?.machineId === machineId && renaming.value?.session === session
}

async function attempt(machineId, job) {
  failure.value = null
  try {
    await job()
    return true
  } catch (err) {
    console.error(err)
    failure.value = { machineId, key: errorKey(err) }
    return false
  }
}

function rename(machineId, job) {
  renaming.value = null
  return attempt(machineId, job)
}

async function newSession(machineId) {
  creating.value = machineId
  const created = await attempt(machineId, () => actions.addSession(machineId))
  creating.value = null
  if (created) {
    setCollapsed(machineId, false)
    emit('navigate')
  }
}

function renameMachine(machineId, label) {
  return rename(machineId, () => actions.renameMachine(machineId, label))
}

function renameSession(machineId, session, text) {
  const name = suggestSessionName(text)
  if (!name) {
    renaming.value = null
    return null
  }
  return rename(machineId, () => actions.renameSession(machineId, session, name))
}

function isSelected(machineId, session) {
  return fleet.selection?.machineId === machineId && fleet.selection?.session === session
}

function open(machineId, session) {
  actions.select(machineId, session)
  emit('navigate')
}

function keyNeedOf(machine) {
  return machine.local ? '' : machineKeyNeed(errorOf(machine.id)?.code, fleet.key, fleet.keyError, machine.key)
}

function errorTextOf(machine) {
  return keyNeedOf(machine) === 'silent' ? 'key.keychainTitle' : errorKey(errorOf(machine.id))
}

function errorOf(machineId) {
  return fleet.status[machineId]?.error
}

function engineOf(machineId) {
  return fleet.engine[machineId]
}

function needsOf(machineId) {
  return fleet.status[machineId]?.needs
}

function updatesInPlace(machine) {
  return Boolean(machine.local && fleet.status[machine.id]?.outdated && needsOf(machine.id)?.code === 'engine_required')
}

function installLabel(machine) {
  const installing = engineOf(machine.id)?.installing
  if (updatesInPlace(machine)) {
    return installing ? t('machines.engineUpdating') : t('machines.engineUpdate')
  }
  return installing ? t('machines.engineInstalling') : t('machines.engineInstall')
}

function needsText(machine) {
  if (updatesInPlace(machine)) {
    return t('errors.engine_outdated_local')
  }
  const key = errorKey(needsOf(machine.id))
  return t(machine.local && te(`${key}_local`) ? `${key}_local` : key)
}

function canInstall(machineId) {
  return ['engine_required', 'engine_lost'].includes(needsOf(machineId)?.code)
}

function newSessionLabel(machineId) {
  return canInstall(machineId) ? t('machines.engineFirst') : t('machines.newSession')
}

function canUpdate(machineId) {
  return fleet.status[machineId]?.state === 'ok' && fleet.status[machineId].outdated && !needsOf(machineId) && !isCollapsed(machineId)
}

function isConnecting(machineId) {
  return fleet.status[machineId]?.state === 'loading'
}

function isLost(machineId) {
  return isOffline(fleet.status[machineId], sessionsOf(machineId))
}

function isBusy(machineId) {
  return fleet.status[machineId]?.state === 'busy'
}

function isListed(machineId) {
  return ['ok', 'busy'].includes(fleet.status[machineId]?.state)
}

function frontState(machineId) {
  return isLost(machineId) ? null : machineState(fleet, machineId)
}

function dotOf(machine) {
  if (isLost(machine.id)) {
    return 'error'
  }
  return keyNeedOf(machine) === 'none' ? 'idle' : fleet.status[machine.id]?.state || 'idle'
}

function offlineLabel(machine) {
  return t('machines.offlineRetry', { label: machine.label })
}
</script>

<template>
  <nav class="sidebar" :class="{ 'sidebar--dragging': drag }" :aria-label="t('sessions.menu')" @pointerdown.capture="forgetDrag" @click.capture="filterClick">
    <header class="sidebar__header">
      <span class="sidebar__brand">{{ t('app.name') }}</span>
      <button
        v-if="canFullscreen"
        class="button button--ghost button--icon"
        type="button"
        :title="t(fullscreen ? 'fullscreen.leave' : 'fullscreen.enter')"
        :aria-label="t(fullscreen ? 'fullscreen.leave' : 'fullscreen.enter')"
        @click="emit('toggle-fullscreen')"
      >
        <AppIcon :name="fullscreen ? 'collapse' : 'expand'" />
      </button>
    </header>

    <div class="sidebar__list scroll-edge">
      <p v-if="fleet.machines.length === 0" class="sidebar__empty muted">{{ t('machines.empty') }}</p>

      <section
        v-for="machine in fleet.machines"
        :key="machine.id"
        class="machine"
        :class="[dragClasses(MACHINES, machine.id), { 'machine--collapsed': isCollapsed(machine.id), 'machine--current': isCollapsed(machine.id) && fleet.selection?.machineId === machine.id }]"
        :data-drag-group="MACHINES"
        :data-drag-id="machine.id"
      >
        <header class="machine__header">
          <span v-if="!isRenaming(machine.id)" class="grip" data-drag-handle aria-hidden="true" @pointerdown="press($event, MACHINES, machine.id)"><AppIcon name="grip" /></span>
          <span class="machine__slot">
            <StateMark v-if="frontState(machine.id)" :name="frontState(machine.id)" />
            <span v-else class="machine__dot" :class="`machine__dot--${dotOf(machine)}`" aria-hidden="true"></span>
          </span>
          <InlineRename
            v-if="isRenaming(machine.id)"
            :value="machine.label"
            :label="t('machines.rename')"
            :maxlength="64"
            @submit="(label) => renameMachine(machine.id, label)"
            @cancel="renaming = null"
          />
          <span v-else class="machine__title" :title="machine.local ? t('machines.thisComputer') : `${machine.user}@${machine.host}`" @pointerdown="press($event, MACHINES, machine.id)" @dblclick="startRename(machine.id)">
            <span class="machine__label">{{ machine.label }}</span>
            <span v-if="isCollapsed(machine.id) && isListed(machine.id)" class="machine__count" role="img" :aria-label="sessionCount(machine.id)" :title="sessionCount(machine.id)">{{ sessionsOf(machine.id).length }}</span>
          </span>
          <button v-if="isLost(machine.id)" class="machine__offline" type="button" :title="offlineLabel(machine)" :aria-label="offlineLabel(machine)" :disabled="isConnecting(machine.id)" @click="actions.reconnect(machine.id)">
            {{ t('machines.offline') }}
            <AppIcon name="retry" />
          </button>
          <button v-else class="button button--ghost button--icon" type="button" :title="newSessionLabel(machine.id)" :aria-label="newSessionLabel(machine.id)" :disabled="creating !== null || Boolean(needsOf(machine.id))" @click="newSession(machine.id)"><AppIcon name="plus" /></button>
          <button v-if="!isCollapsed(machine.id)" class="button button--ghost button--icon" type="button" :title="t('machines.edit', { label: machine.label })" :aria-label="t('machines.edit', { label: machine.label })" @click="emit('edit-machine', machine)"><AppIcon name="edit" /></button>
          <button
            class="button button--ghost button--icon machine__toggle"
            type="button"
            :title="t('machines.toggle', { label: machine.label })"
            :aria-label="t('machines.toggle', { label: machine.label })"
            :aria-expanded="!isCollapsed(machine.id)"
            @click="setCollapsed(machine.id, !isCollapsed(machine.id))"
          >
            <AppIcon name="chevron" />
          </button>
        </header>

        <p v-if="isBusy(machine.id)" class="machine__hint muted">{{ t('machines.slow') }}</p>

        <div v-if="keyNeedOf(machine) === 'none' && !isLost(machine.id)" class="machine__notice">
          <p>{{ t('key.machineNone') }}</p>
          <div class="machine__actions">
            <button class="button" type="button" @click="emit('edit-machine', machine)">{{ t('key.choose') }}</button>
            <button class="button" type="button" @click="emit('set-up-key')">{{ t('key.createDroverKey') }}</button>
          </div>
        </div>
        <div v-else-if="errorOf(machine.id) && !isLost(machine.id)" class="machine__notice" role="alert">
          <p class="error-text">{{ t(errorTextOf(machine)) }}</p>
          <p v-if="engineOf(machine.id)?.error" class="error-text">{{ t(errorKey(engineOf(machine.id).error)) }}</p>
          <div class="machine__actions">
            <button v-if="!machine.local && ['host_key_changed', 'host_key_unknown'].includes(errorOf(machine.id).code)" class="button" type="button" @click="emit('review-host-key', machine)">
              {{ t('machines.hostKeyReview') }}
            </button>
            <template v-else>
              <button v-if="keyNeedOf(machine) === 'locked'" class="button" type="button" @click="emit('set-up-key')">
                {{ t('key.unlock') }}
              </button>
              <button v-if="!machine.local && ['auth_failed', 'key_unknown', 'windows_machine'].includes(errorOf(machine.id).code)" class="button" type="button" @click="emit('edit-machine', machine)">
                {{ t('machines.fix') }}
              </button>
              <button v-if="errorOf(machine.id).code !== 'windows_machine'" class="button" type="button" :disabled="isConnecting(machine.id) || engineOf(machine.id)?.installing" @click="actions.reconnect(machine.id)">
                {{ isConnecting(machine.id) ? t('machines.connecting') : t('common.retry') }}
              </button>
            </template>
          </div>
        </div>
        <p v-else-if="isConnecting(machine.id) && !isLost(machine.id)" class="machine__hint muted">{{ t('machines.connecting') }}</p>
        <div v-else-if="needsOf(machine.id) && !isCollapsed(machine.id)" class="machine__notice">
          <p class="muted">{{ needsText(machine) }}</p>
          <p v-if="engineOf(machine.id)?.error" class="error-text" role="alert">{{ t(errorKey(engineOf(machine.id).error)) }}</p>
          <div v-if="canInstall(machine.id)" class="machine__actions">
            <button class="button" type="button" :disabled="engineOf(machine.id)?.installing" @click="actions.installEngine(machine.id)">
              {{ installLabel(machine) }}
            </button>
          </div>
        </div>
        <p v-else-if="!isCollapsed(machine.id) && !isBusy(machine.id) && sessionsOf(machine.id).length === 0" class="machine__hint muted">{{ t('machines.noSession') }}</p>

        <template v-if="canUpdate(machine.id)">
          <button class="machine__update" type="button" :disabled="engineOf(machine.id)?.installing" @click="actions.installEngine(machine.id)">
            {{ engineOf(machine.id)?.installing ? t('machines.engineUpdating') : t('machines.engineUpdate') }}
          </button>
          <p v-if="engineOf(machine.id)?.error" class="machine__hint error-text" role="alert">{{ t(errorKey(engineOf(machine.id).error)) }}</p>
        </template>

        <div v-if="failure?.machineId === machine.id" class="machine__notice" role="alert">
          <p class="error-text">{{ t(failure.key) }}</p>
          <button class="button" type="button" @click="failure = null">{{ t('common.close') }}</button>
        </div>

        <ul v-if="!isCollapsed(machine.id)" class="machine__sessions">
          <li
            v-for="session in sessionsOf(machine.id)"
            :key="session.name"
            class="machine__session"
            :class="dragClasses(SESSIONS + machine.id, session.name)"
            :data-drag-group="SESSIONS + machine.id"
            :data-drag-id="session.name"
          >
            <span v-if="!isRenaming(machine.id, session.name)" class="grip" data-drag-handle aria-hidden="true" @pointerdown="press($event, SESSIONS + machine.id, session.name)"><AppIcon name="grip" /></span>
            <div v-if="isRenaming(machine.id, session.name)" class="session session--renaming">
              <InlineRename
                :value="session.label"
                :label="t('sessions.rename')"
                :maxlength="32"
                @submit="(name) => renameSession(machine.id, session.name, name)"
                @cancel="renaming = null"
              />
            </div>
            <button
              v-else
              class="session"
              :class="{ 'session--selected': isSelected(machine.id, session.name), 'session--lost': isLost(machine.id) }"
              type="button"
              :aria-current="isSelected(machine.id, session.name) ? 'true' : undefined"
              @click="open(machine.id, session.name)"
              @pointerdown="press($event, SESSIONS + machine.id, session.name)"
              @dblclick="startRename(machine.id, session.name)"
            >
              <span class="session__name">{{ session.label }}</span>
              <StateMark v-if="sessionState(fleet, machine.id, session)" :name="sessionState(fleet, machine.id, session)" />
              <span class="session__count" role="img" :aria-label="tabCount(session)" :title="tabCount(session)">{{ session.tabs.length }}</span>
            </button>
          </li>
        </ul>
      </section>
    </div>

    <footer class="sidebar__footer">
      <button class="button sidebar__add" type="button" @click="emit('add-machine')">
        <AppIcon class="sidebar__add-mark" name="plus" />
        {{ t('machines.add') }}
      </button>
      <button ref="settingsButton" class="button button--ghost button--icon sidebar__settings" type="button" :title="t('settings.title')" :aria-label="t('settings.title')" @click="emit('open-settings')"><AppIcon name="settings" /></button>
    </footer>
  </nav>
</template>

<style lang="scss" scoped src="./SideBar.scss"></style>
