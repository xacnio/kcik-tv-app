// The end-to-end encrypted messenger. Its chats, keys and privacy choices stay in the engine's own
// sealed state (storage key `kcm`); the bridged settings below are read and written there through
// the worker, so nothing about them moves or changes for existing users.

import { ICONS } from '../../icons.js'

export default {
  id: 'messenger',
  category: 'messenger',
  name: 'featMessengerName',
  description: 'featMessengerDesc',
  icon: ICONS.messenger,
  defaultEnabled: true,
  // Handles its own setting changes, so toggling one doesn't close open chat windows.
  live: true,
  settings: [
    { type: 'toggle', key: 'profileButtons', label: 'msgProfileButtons', desc: 'msgProfileButtonsDesc', default: true },
    { type: 'toggle', key: 'notifications', label: 'msgNotifications', desc: 'msgNotificationsDesc', default: true },
    { type: 'toggle', key: 'presence', label: 'showPresence', desc: 'showPresenceDesc', default: true, store: 'bridge' },
    { type: 'toggle', key: 'readReceipts', label: 'readReceipts', desc: 'readReceiptsDesc', default: true, store: 'bridge' },
    {
      type: 'select',
      key: 'policy',
      label: 'whoCanWrite',
      default: 'contacts',
      store: 'bridge',
      options: [
        { value: 'contacts', label: 'policyContacts' },
        { value: 'nobody', label: 'policyNobody' },
      ],
    },
  ],
}
