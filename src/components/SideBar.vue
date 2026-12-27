<script setup>
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { isLastUseOfKey } from '../shared/keys'
import { suggestSessionName } from '../shared/names'
import { actions, fleet } from '../stores/fleet'
import InlineRename from './InlineRename.vue'

const emit = defineEmits(['add-machine', 'review-host-key', 'choose-key', 'navigate'])
const { t } = useI18n()
const removing = ref(null)
const renaming = ref(null)
const failure = ref(null)
const creating = ref(null)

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

function isActive(session) {
  return session.tabs.some((tab) => tab.idleSeconds < 60)
}

function open(machineId, session) {
  actions.select(machineId, session)
  emit('navigate')
}

async function remove(machineId) {
  removing.value = null
  await actions.removeMachine(machineId)
}
</script>

<template>
  <nav class="sidebar" :aria-label="t('sessions.menu')">
    <header class="sidebar__header">
      <span class="sidebar__brand">{{ t('app.name') }}</span>
    </header>

    <div class="sidebar__list">
      <p v-if="fleet.machines.length === 0" class="sidebar__empty muted">{{ t('machines.empty') }}</p>

      <section v-for="machine in fleet.machines" :key="machine.id" class="machine">
        <header class="machine__header">
          <span class="machine__dot" :class="`machine__dot--${fleet.status[machine.id]?.state || 'idle'}`" aria-hidden="true"></span>
          <InlineRename
            v-if="isRenaming(machine.id)"
            :value="machine.label"
            :label="t('machines.rename')"
            :maxlength="64"
            @submit="(label) => renameMachine(machine.id, label)"
            @cancel="renaming = null"
          />
          <span v-else class="machine__label" :title="`${machine.user}@${machine.host}`" @dblclick="startRename(machine.id)">{{ machine.label }}</span>
          <button class="button button--ghost" type="button" :title="t('machines.newSession')" :aria-label="t('machines.newSession')" :disabled="creating !== null" @click="newSession(machine.id)">+</button>
          <button class="button button--ghost" type="button" :title="t('common.remove')" :aria-label="t('common.remove')" @click="removing = machine.id">✕</button>
        </header>

        <div v-if="removing === machine.id" class="machine__notice">
          <p>{{ t('machines.removeConfirm', { label: machine.label }) }}</p>
          <p v-if="isLastUseOfKey(fleet.machines, machine)">{{ t('machines.removeKey') }}</p>
          <button class="button" type="button" @click="removing = null">{{ t('common.cancel') }}</button>
          <button class="button button--danger" type="button" @click="remove(machine.id)">{{ t('common.remove') }}</button>
        </div>

        <p v-if="fleet.status[machine.id]?.state === 'loading'" class="machine__hint muted">{{ t('machines.connecting') }}</p>
        <div v-else-if="fleet.status[machine.id]?.state === 'error'" class="machine__notice" role="alert">
          <p class="error-text">{{ t(errorKey(fleet.status[machine.id].error)) }}</p>
          <button
            v-if="['host_key_changed', 'host_key_unknown'].includes(fleet.status[machine.id].error.code)"
            class="button"
            type="button"
            @click="emit('review-host-key', machine)"
          >
            {{ t('machines.hostKeyReview') }}
          </button>
          <template v-else>
            <button class="button" type="button" @click="actions.refreshSessions(machine.id)">{{ t('common.retry') }}</button>
            <button
              v-if="['auth_failed', 'key_unknown'].includes(fleet.status[machine.id].error.code)"
              class="button"
              type="button"
              @click="emit('choose-key', machine)"
            >
              {{ t('machines.chooseKey') }}
            </button>
          </template>
        </div>
        <p v-else-if="(fleet.sessions[machine.id] || []).length === 0" class="machine__hint muted">{{ t('machines.noSession') }}</p>

        <div v-if="failure?.machineId === machine.id" class="machine__notice" role="alert">
          <p class="error-text">{{ t(failure.key) }}</p>
          <button class="button" type="button" @click="failure = null">{{ t('common.close') }}</button>
        </div>

        <ul class="machine__sessions">
          <li v-for="session in fleet.sessions[machine.id] || []" :key="session.name">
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
              :class="{ 'session--selected': isSelected(machine.id, session.name) }"
              type="button"
              :aria-current="isSelected(machine.id, session.name) ? 'true' : undefined"
              @click="open(machine.id, session.name)"
              @dblclick="startRename(machine.id, session.name)"
            >
              <span class="session__name">{{ session.label }}</span>
              <span v-if="isActive(session)" class="session__activity" :title="t('sessions.active')"></span>
              <span class="session__count">{{ t('sessions.tabs', { count: session.tabs.length }, session.tabs.length) }}</span>
            </button>
          </li>
        </ul>
      </section>
    </div>

    <footer class="sidebar__footer">
      <button class="button sidebar__add" type="button" @click="emit('add-machine')">{{ t('machines.add') }}</button>
    </footer>
  </nav>
</template>

<style lang="scss" scoped src="./SideBar.scss"></style>
