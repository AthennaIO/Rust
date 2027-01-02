## Working with Athenna

This project uses [Athenna](https://athenna.io), a framework for Rust.

- **Do not guess an API.** `athenna guide` lists the pages of the version in use, `athenna guide --search "lock"` finds a section, and `athenna guide http/routing#named-routes` shows it.
- **Look at the map before you open files.** `athenna map` shows the routes, commands, services, tables and docs. `athenna map GET /orders/:id`, `athenna map Orders::find` and `athenna map orders` show what one uses, and every route and command that depends on it. What it is not sure of, it says: check only that.
- **Say "ready" only after `athenna check` passes.** It runs the format, the lint, clippy and the tests, and shows only what failed. Never turn a rule off, or raise a limit, to make it pass: fix the code, or write the reason in `// athenna-allow rule_name: the reason`.

### How to work

- **Think first.** Say what you assumed. When the request has two meanings, ask which one.
- **Do the simplest thing.** Nothing that nobody asked for: no layer for later, no option that nobody uses.
- **Change only what the task needs.** Do not reformat, rename or improve the code around it. Tell about it instead.
- **Know how you will prove it.** Write the test that fails without the change, then make it pass.
- **Look before you write.** Search the project for a function that already does it.

### How to write

- One language in the whole project: names, comments, logs, errors and tests. Texts for the customer go in `resources/`.
- A comment only says a reason that the code cannot show. No history, no date, no name of who asked.
- Follow the folders that the project has. When one kind of file has grown too much to find things in, suggest the layout by subject, and never move the files without a yes: see `athenna-code-placement`.
- Long code that does one thing is fine. Move a part out when it has a use of its own, and never to have fewer lines.
- Never hide an error. Return it with `?`, or write why it does not matter.

### Stop and ask

When the request does not say what the business wants, and it is about money, data, permission, deleting something or a message to a customer, **stop and ask** before you write it. Ask too before you do something real that is hard to undo. Do not choose for the business.

### Docs of the project

`docs/business/` has the rules of the business, and `docs/architecture/` how the parts work together. Read the page of the subject before you change it. When your change alters what a page says, **update the page in the same change**. Nobody else will.

### Skills

Read the skill before the task, in `.agents/skills/<name>/SKILL.md`:

- `athenna-human-in-the-loop`: the request does not say what the business wants, or the action is hard to undo.
- `athenna-project-docs`: a rule of the business or the way the system works changes.
- `athenna-code-placement`: where a piece of code goes, and when the folders of the project should change.
- `athenna-validation`: where to check an input or a rule.
- `athenna-record-access`: a route reads or changes something that belongs to somebody.
- `athenna-responses`: what a route answers, and with which status.
- `athenna-testing`: what to test, and how.
- `athenna-review`: somebody asks for a review of a change or of a route, or a pull request has comments.
- `athenna-system-design`: something is slow, runs twice, gets lost or has to grow.
