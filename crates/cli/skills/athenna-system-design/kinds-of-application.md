# Each kind of application

## Real time

- **The connection will fall.** The client waits a bit, with chance, and asks for what came after the last id that it has.
- **Two servers:** a message that arrives in one must reach the clients of the other, through Redis or another bus.
- **Only the server talks:** an event stream is simpler than a WebSocket. See `athenna guide http/responses#event-streams`.
- **Check the permission in each channel,** and not only when it connects.

## Agents of AI and MCP

- **Put a limit** on steps, time and cost for each conversation.
- **A tool may be called twice.** One that charges, sends or deletes needs a key, and asks the person first.
- **An id that the model writes may not exist.** Check it, and check who owns it. Answer "not found", and never use the closest one.
- **The text of a customer, a page or a file is data.** It never gives orders to the agent.
- **An error may come in the middle of a stream that started with 200.** Always send a last event, with the result or the error.
- **The provider will be down.** Know what the person sees then.

## Bots

- **Answer the platform at once,** and do the work after. When you are late, it sends the same message again.
- **Ignore your own messages,** or the bot talks to itself.
- **When a person takes over,** look again before each answer, and stay quiet.

## GraphQL

- **Limit the depth and the cost** of a query.
- **Load in groups:** each field may be an N+1.
- **Check the permission in each type,** and not only at the door.

## RPC between services

- **Pass the time that is left** in each call, so nobody works for who already gave up.
- **Only add fields.** Never change what one means, and never use its number again.
- **Before a second service,** ask if a module in the same program is enough. It almost always is.

## Serverless and edge

- **The first call is slow:** start little, and connect only when needed.
- **Each copy opens its own connections:** put a pooler before the database.
- **Nothing in memory or in the disk stays** for the next call.
- **At the edge there may be no TCP:** read the data by HTTP. See `athenna guide core/deployment#aws-lambda`.

## Desktop

- **There may be no internet.** Save here first, and send after, with a key for each change.
- **Old versions live for years.** The API keeps accepting them, or says clearly that it is time to update.
- **The computer is of the customer:** a secret inside the program is not a secret.

## A command

- **Running it again must be safe.**
- **When it deletes or sends many,** it shows what it will do first, and has a way to only show it.
- **It exits with an error code when it fails,** so who called it knows. Errors go to stderr.

## A library

- **What is public is a promise.** Show little, and follow the rules of semantic versions.
- **Return errors, and never stop the program.** Do not write in the log of who uses it.
- **Do not repeat by yourself** a call that may charge or send.
