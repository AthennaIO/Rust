import { Listeners } from './listeners.ts'
import { read, type Received } from './protocol.ts'

/** How long the server has to answer a question, and to greet a new connection. */
const ANSWER_WAIT = 10_000

/** The longest wait before another try. */
const LONGEST_WAIT = 30_000

export type ConnectionStatus = 'closed' | 'connecting' | 'connected' | 'reconnecting'

interface Greeting {
  socket_id: string
  activity_timeout: number
}

/** One connection, opened again when it falls. */
export class Connection {
  readonly messages = new Listeners<Received>()
  readonly changes = new Listeners<ConnectionStatus>()
  readonly #url: () => string
  #socket: WebSocket | null = null
  #status: ConnectionStatus = 'closed'
  #id: string | null = null
  #tries = 0
  #silence = 0
  #retry: ReturnType<typeof setTimeout> | undefined
  #watch: ReturnType<typeof setTimeout> | undefined

  constructor(url: () => string) {
    this.#url = url
  }

  get status(): ConnectionStatus {
    return this.#status
  }

  /** The id that the server gave, while it is connected. */
  get id(): string | null {
    return this.#id
  }

  open(): void {
    if (this.#status !== 'closed') {
      return
    }

    globalThis.addEventListener?.('online', this.#wake)
    globalThis.document?.addEventListener('visibilitychange', this.#wake)
    this.#connect('connecting')
  }

  close(): void {
    globalThis.removeEventListener?.('online', this.#wake)
    globalThis.document?.removeEventListener('visibilitychange', this.#wake)
    this.#forget()?.close(1000)
    this.#tries = 0
    this.#change('closed')
  }

  write(message: object): boolean {
    if (!this.#id || this.#socket?.readyState !== WebSocket.OPEN) {
      return false
    }

    this.#socket.send(JSON.stringify(message))

    return true
  }

  #connect(status: ConnectionStatus): void {
    const socket = new WebSocket(this.#url())

    this.#socket = socket
    this.#change(status)
    // A network may accept the connection and never answer.
    this.#watch = setTimeout(() => this.#fall(), ANSWER_WAIT)

    socket.onmessage = ({ data }) => this.#receive(data)
    socket.onclose = ({ code }) => this.#fall(code)
  }

  #receive(text: unknown): void {
    const message = read(text)

    if (!message) {
      return
    }

    if (message.event === 'pusher:connection_established') {
      const greeting = message.data as Greeting

      this.#id = greeting.socket_id
      this.#silence = greeting.activity_timeout * 1000
      this.#tries = 0
      this.#listen()
      this.#change('connected')
      return
    }

    this.#listen()

    if (message.event === 'pusher:ping') {
      this.write({ event: 'pusher:pong', data: {} })
    } else if (message.event !== 'pusher:pong') {
      this.messages.emit(message)
    }
  }

  /** After a silence, ask if the server is there: a browser does not see a dead connection. */
  #listen(): void {
    clearTimeout(this.#watch)
    this.#watch = setTimeout(() => this.#ask(), this.#silence)
  }

  #ask(): void {
    clearTimeout(this.#watch)
    this.#watch = setTimeout(() => this.#fall(), ANSWER_WAIT)
    this.write({ event: 'pusher:ping', data: {} })
  }

  /** The computer woke up, or the network came back: do not wait for the clock. */
  readonly #wake = () => {
    if (globalThis.document?.visibilityState === 'hidden') {
      return
    }

    if (this.#id) {
      this.#ask()
    } else if (this.#retry !== undefined) {
      clearTimeout(this.#retry)
      this.#retry = undefined
      this.#connect('reconnecting')
    }
  }

  #fall(code?: number): void {
    this.#forget()?.close()

    // The codes of Pusher that say that another try has the same end.
    if (code !== undefined && code >= 4000 && code < 4100) {
      this.close()
      return
    }

    this.#change('reconnecting')
    this.#retry = setTimeout(() => {
      this.#retry = undefined
      this.#connect('reconnecting')
    }, backoff(this.#tries++))
  }

  /** Let go of the connection, whose events no longer matter. */
  #forget(): WebSocket | null {
    const socket = this.#socket

    clearTimeout(this.#watch)
    clearTimeout(this.#retry)
    this.#retry = undefined
    this.#socket = null
    this.#id = null

    if (socket) {
      socket.onmessage = null
      socket.onclose = null
    }

    return socket
  }

  #change(status: ConnectionStatus): void {
    if (this.#status !== status) {
      this.#status = status
      this.changes.emit(status)
    }
  }
}

/** Longer after each try, and drawn, so the browsers do not come back all at once. */
export function backoff(tries: number): number {
  const longest = Math.min(LONGEST_WAIT, 1000 * 2 ** tries)

  return longest * (0.2 + 0.8 * Math.random())
}
