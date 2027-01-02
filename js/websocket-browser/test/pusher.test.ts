import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { after, before, test } from 'node:test'

import { Server, until } from './server.ts'

// The client of Pusher itself, which proves that the server speaks its protocol.
const Pusher = createRequire(import.meta.url)('pusher-js')
const server = new Server(39_104)

before(() => server.start())
after(() => server.stop())

test('the client of Pusher enters, receives, whispers and sees who is there', async () => {
  const connect = (user: string) =>
    new Pusher('key', {
      cluster: '',
      wsHost: '127.0.0.1',
      wsPort: server.port,
      wsPath: '/websocket',
      forceTLS: false,
      enabledTransports: ['ws'],
      disableStats: true,
      channelAuthorization: {
        customHandler: async (
          { socketId, channelName }: { socketId: string; channelName: string },
          done: (error: Error | null, grant: object | null) => void
        ) => {
          const path = channelName.replace(/^(private|presence)-/, '').replaceAll('.', '/')
          const response = await fetch(`${server.url}/channels/${path}`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${user}` },
            body: JSON.stringify({ socket_id: socketId })
          })

          done(response.ok ? null : new Error(`${response.status}`), await response.json())
        }
      }
    })
  const [ana, lima] = [connect('ana'), connect('lima')]

  try {
    const received: unknown[] = []
    const order = ana.subscribe('private-orders.7')
    const room = ana.subscribe('presence-rooms.3')
    const refused = ana.subscribe('private-orders.100')
    const other = lima.subscribe('private-orders.7')
    let status = ''

    order.bind('paid', (data: unknown) => received.push(data))
    order.bind('client-typing', (data: unknown) => received.push(data))
    refused.bind('pusher:subscription_error', (error: { error: string }) => (status = error.error))
    await until(() => order.subscribed && other.subscribed && room.subscribed, 'the channels')
    await until(() => status !== '', 'the refusal')
    assert.match(status, /403/)
    assert.equal(room.members.me.id, 'ana')

    await server.send('orders.7', 'paid', { total: 42 })
    await until(() => received.length === 1)
    other.trigger('client-typing', { on: true })
    await until(() => received.length === 2)
    assert.deepEqual(received, [{ total: 42 }, { on: true }])

    lima.subscribe('presence-rooms.3')
    await until(() => room.members.count === 2, 'the other person')
    lima.disconnect()
    await until(() => room.members.count === 1, 'the other person to leave')
  } finally {
    ana.disconnect()
    lima.disconnect()
  }
})
