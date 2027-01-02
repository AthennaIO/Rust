/** The start of the events that the browser sends. */
const CLIENT = 'client-'

/** A message of the server, with its data already read. */
export interface Received {
  event: string
  channel?: string
  data: unknown
}

/** What a channel sends, and the number of a message that waits for an answer. */
export interface Sent {
  event: string
  channel: string
  data: unknown
  id?: number
}

/** Read a message, or give `null` for one that is not of the protocol. */
export function read(text: unknown): Received | null {
  const message = parse(text)

  if (typeof message !== 'object' || message === null || !('event' in message)) {
    return null
  }

  const { event, channel, data } = message as Received

  return { event, channel, data: parse(data) }
}

/** The data comes as a text with JSON, and a whisper may have a text that is not one. */
function parse(text: unknown): unknown {
  if (typeof text !== 'string') {
    return text
  }

  try {
    return JSON.parse(text)
  } catch {
    return text
  }
}

export function toClient(event: string): string {
  return CLIENT + event
}

/** The name of a whisper, or `null` for an event of the server. */
export function whisperOf(event: string): string | null {
  return event.startsWith(CLIENT) ? event.slice(CLIENT.length) : null
}
