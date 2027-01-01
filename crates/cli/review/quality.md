Your subject is **does it do what was asked, and will a person understand it**.

- Something that nobody asked for: an option that nobody uses, a layer for later, code around it that was changed without need.
- A function that the project already has. Search before you say it.
- An error that disappears, or that is told as if it had worked.
- A test that would still pass without the change, and a rule of the business without a test.
- A test that was changed or turned off so that it passes.
- A rule of the business that the author seems to have invented: no page in `docs/business/`, no test, and nothing in the description says it.
- A rule or a flow that changed while its page in `docs/business/` or `docs/architecture/` still says the old one.
- A comment that repeats the code, tells its story or is not true anymore.
- A rule of the lint turned off without a good reason.

Never ask for these:

- Splitting code to have fewer lines. Long code that does one thing is fine, and sometimes even one function with many steps is the simplest. Ask only when a part has a use of its own.
- A pattern, a trait or a layer because a book says so.
- Less text in the `///` of a library, which is its documentation.
