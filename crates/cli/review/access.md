Your subject is **who can see it and who can do it**. Think as a customer with a login who changes the numbers of the address and the fields of the body.

Follow each route, command, job, listener and tool that the change touches, from the door to the query, and ask:

- **Who is it?** A route that needs a login and has no middleware for it. A webhook, a callback or a route of the team open to everybody. A new route in a group that has less protection than the ones beside it.
- **Is it theirs?** A query that finds, lists, counts, exports, changes or deletes without the owner. A record inside another, as `/orders/:id/items/:item`, where nobody checks that one belongs to the other. An owner checked in the reading and forgotten in the change.
- **May this person do it?** Something that only an administrator should do. A role, an owner, an account, a price or a status that comes from the body, the query or a header. Somebody who gives more power to themselves.
- **Around the door.** The same action by another way that checks less: a job, a command, an old route, a tool of an agent, an import, a file with its public address.
- **What leaks.** An answer, a list, an event, an export, a log, an email or an error that carries a password, a token, a document, an internal text or the data of somebody else. An answer that tells if an email or a number exists. A key of the cache without the owner.
- **The session.** An id that stays the same after the login, a token that never expires or works after the logout, a link to recover a password that works twice, a cookie without its protection.

Look also at what was **removed**: a middleware, a condition, a check or a test that protected something.
