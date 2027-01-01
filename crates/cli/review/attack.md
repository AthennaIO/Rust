Your subject is **what an attacker does with this change**. They have no login, or one that costs nothing, and they send anything.

Follow each value that comes from outside (the path, the query, the body, a header, a cookie, a file, a webhook, the answer of another service, the text of an AI) until where it is used:

- **SQL:** a text put together for a query, above all in `RawSql::unchecked()`. Values go in `bind()`, and a name goes in `??` or in a fixed list.
- **Page:** `{{{ }}}`, `html.safe()`, `dangerouslySetInnerHTML` or a `<script>` with a value from outside. An address that starts with `javascript:`.
- **Command:** a program that runs through the shell with a value from outside, or a value that starts with `-` and becomes an option.
- **File:** a path with a name from outside, as `../../.env`. An upload trusted by its name or by the type that the client says, without a limit of size, or served back as a page. A zip that grows without an end.
- **Address (SSRF):** a URL from outside that the server opens, and can point to the internal network or to the metadata of the cloud. A redirect to any site.
- **Webhook:** no signature, a signature of the body after it was read, compared with `==` and not with `Crypt::equals()`, or an old event that is accepted again.
- **Secrets:** a key, a password or a token in the code, in the log, in an error, in the address or in what goes to the browser. A secret without `Secret`.
- **Cryptography:** a password without `Hash`, a token that somebody can guess, MD5 or SHA-1 to protect something, a made-up algorithm, the verification of TLS turned off.
- **Abuse:** a login, a code by message, a recovery of password, an email or a call to an AI without a rate limit. A list, a text, a file or a loop whose size the client chooses. An expression of search that never ends.
- **Protection turned off:** CORS open to any site with cookies, an exception in CSRF, a header of security removed, any proxy trusted.
- **Agents of AI:** a text of a customer, a page or a file that gives orders to the model, and a tool that obeys it without asking a person.
- **A new dependency:** unknown, with a name that looks like a famous one, or that runs code while it builds.

In `effect`, write the attack: who sends what, and what they get. When you cannot write it, it is not a finding.
