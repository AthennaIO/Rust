import { Channel, type ChannelKind, type Line } from './channel.ts'
import { backoff, Connection, type ConnectionStatus } from './connection.ts'
import { ChannelError, type ErrorBody } from './error.ts'
import { Listeners, type Stop } from './listeners.ts'
import { PresenceChannel } from './presence.ts'
import type { Received } from './protocol.ts'

/** The `websocket.path` of the server, when nobody changes it. */
const PATH = '/websocket'

/** How long the server has to let the browser in. */
const ANSWER_WAIT = 10_000

export interface WebSocketOptions {
  /** Where the server is, as `https://api.example.com/websocket`. It is `/websocket` of the page. */
  url?: string
  /** The headers of the request that asks to enter a channel, as a token. Read each time. */
  headers?: () => Record<string, string> | Promise<Record<string, string>>
  /** When the cookies go in that request, as in `fetch`. */
  credentials?: RequestCredentials
}

interface Grant {
  auth?: string
  channel_data?: string
}

/** The channels of a server, in one connection, which opens with the first channel. */
export class WebSocketClient {
  readonly #options: WebSocketOptions
  readonly #connection: Connection
  readonly #channels = new Map<string, Channel>()
  /** What each channel does when the server does not let it in. */
  readonly #retries = new Map<Channel, ReturnType<typeof setTimeout>>()
  readonly #reconnects = new Listeners<void>()
  readonly #line: Line
  #wasConnected = false

  constructor(options: WebSocketOptions = {}) {
    this.#options = options
    this.#connection = new Connection(() => `${this.#url().replace(/^http/, 'ws')}/app/athenna`)
    this.#connection.changes.add(status => this.#changed(status))
    this.#connection.messages.add(message => this.#receive(message))
    this.#line = {
      write: message => this.#connection.write(message),
      leave: channel => this.#leave(channel)
    }
  }

  /** The header `X-Socket-ID` of a request, so `.except(&ctx)` leaves this page out. */
  get id(): string | null {
    return this.#connection.id
  }

  get status(): ConnectionStatus {
    return this.#connection.status
  }

  /** Know that the connection opened, fell or closed. */
  onStatus(listener: (status: ConnectionStatus) => void): Stop {
    return this.#connection.changes.add(listener)
  }

  /**
   * Know that the connection came back. The events of the time without it are lost, so read
   * what the page shows again.
   */
  onReconnect(listener: () => void): Stop {
    return this.#reconnects.add(listener)
  }

  /** Enter a channel of `WebSocket::channel()`. Two calls give the same one. */
  channel(name: string): Channel {
    return this.#enter(name, 'private', () => new Channel(name, 'private', this.#line))
  }

  /** Enter a channel of `WebSocket::public()`. */
  public(name: string): Channel {
    return this.#enter(name, 'public', () => new Channel(name, 'public', this.#line))
  }

  /** Enter a channel of `WebSocket::presence()`, which shows who is in it. */
  presence<T = unknown>(name: string): PresenceChannel<T> {
    return this.#enter(name, 'presence', () => new PresenceChannel<T>(name, this.#line))
  }

  /** Go out of every channel and close the connection. */
  close(): void {
    const channels = [...this.#channels.values()]

    this.#channels.clear()
    this.#connection.close()
    channels.forEach(channel => {
      this.#settle(channel)
      channel.change('left')
    })
  }

  #enter<C extends Channel>(name: string, kind: ChannelKind, create: () => C): C {
    const known = this.#channels.get(name)

    if (known) {
      if (known.kind !== kind) {
        throw new Error(`The channel ${name} is already open as ${known.kind}, not ${kind}.`)
      }

      return known as C
    }

    const channel = create()

    this.#channels.set(name, channel)
    this.#connection.open()
    void this.#join(channel)

    return channel
  }

  #leave(channel: Channel): void {
    if (this.#channels.get(channel.name) !== channel) {
      return
    }

    this.#channels.delete(channel.name)
    this.#settle(channel)
    this.#connection.write({ event: 'pusher:unsubscribe', data: { channel: channel.wire } })
    channel.change('left')

    if (this.#channels.size === 0) {
      this.#connection.close()
    }
  }

  #changed(status: ConnectionStatus): void {
    if (status === 'connected') {
      this.#channels.forEach(channel => void this.#join(channel))

      if (this.#wasConnected) {
        this.#reconnects.emit()
      }

      this.#wasConnected = true
    } else if (status === 'closed') {
      this.#wasConnected = false
    } else {
      this.#channels.forEach(channel => {
        this.#settle(channel)
        channel.change('joining')
      })
    }
  }

  /** Ask the server to enter, and bring its signature to the socket. */
  async #join(channel: Channel, tries = 0): Promise<void> {
    const id = this.id
    // The answer of an old connection, or of a channel that the page left, is no longer good.
    const isCurrent = () => this.id === id && this.#channels.get(channel.name) === channel

    this.#settle(channel)
    channel.change('joining')

    if (!id) {
      return
    }

    try {
      const grant = channel.kind === 'public' ? {} : await this.#ask(channel, id)

      if (isCurrent()) {
        const data = { ...grant, channel: channel.wire }

        this.#connection.write({ event: 'pusher:subscribe', data })
        // The server drops what passes its limit, and a channel does not wait forever.
        this.#retry(channel, ANSWER_WAIT, tries)
      }
    } catch (error) {
      if (!isCurrent()) {
        return
      }

      if (error instanceof ChannelError && !isPassing(error.status)) {
        channel.refuse(error)
        return
      }

      // The server or the network failed, which says nothing about the person.
      this.#retry(channel, backoff(tries), tries)
    }
  }

  #retry(channel: Channel, wait: number, tries: number): void {
    this.#retries.set(
      channel,
      setTimeout(() => void this.#join(channel, tries + 1), wait)
    )
  }

  #settle(channel: Channel): void {
    clearTimeout(this.#retries.get(channel))
    this.#retries.delete(channel)
  }

  async #ask(channel: Channel, id: string): Promise<Grant> {
    const path = channel.name.split('.').map(encodeURIComponent).join('/')
    const response = await fetch(`${this.#url()}/channels/${path}`, {
      method: 'POST',
      credentials: this.#options.credentials ?? 'same-origin',
      headers: {
        Accept: 'application/json',
        'Content-Type': 'application/json',
        ...csrf(),
        ...(await this.#options.headers?.())
      },
      body: JSON.stringify({ socket_id: id })
    })

    if (response.ok) {
      return (await response.json()) as Grant
    }

    const body = (await response.json().catch(() => ({}))) as ErrorBody

    throw new ChannelError({ ...body, status: response.status })
  }

  #receive(message: Received): void {
    if (message.event === 'pusher:error') {
      console.error('The server of the channels:', message.data)
      return
    }

    const channel = [...this.#channels.values()].find(each => each.wire === message.channel)

    if (!channel) {
      return
    }

    if (message.event === 'pusher:subscription_error') {
      this.#settle(channel)
      const { error, status } = message.data as { error: string; status: number }

      channel.refuse(new ChannelError({ status, message: error }))
      return
    }

    channel.receive(message)

    if (message.event === 'pusher_internal:subscription_succeeded') {
      this.#settle(channel)
      channel.change('joined')
    }
  }

  #url(): string {
    const url = new URL(this.#options.url ?? PATH, globalThis.location?.href)

    return url.href.replace(/\/$/, '')
  }
}

/** If the same request may pass later. */
function isPassing(status: number): boolean {
  return status === 429 || status >= 500
}

/** The token of the middleware `csrf`, for a browser that does not say where a request is from. */
function csrf(): Record<string, string> {
  const cookie = globalThis.document?.cookie.match(/(?:^|;\s*)XSRF-TOKEN=([^;]*)/)?.[1]

  return cookie ? { 'X-XSRF-TOKEN': decodeURIComponent(cookie) } : {}
}
