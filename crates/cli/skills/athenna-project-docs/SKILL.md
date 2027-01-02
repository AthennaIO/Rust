---
name: athenna-project-docs
description: Use when a change creates or alters a rule of the business or how the parts of the system work together, when somebody asks to document the project, or to learn how it works. Says what to write in docs/business and docs/architecture, and what to leave out.
---

# The docs of the project

You write them, in the same change as the code. They tell how things are **today**, for a person and for the next agent.

| Folder | Answers | Examples |
| --- | --- | --- |
| `docs/business/` | What does the business want? | `cancellation.md`, `prices.md`, `permissions.md` |
| `docs/architecture/` | How does it work, and why this way? | `payments.md`, `notifications.md` |

## When to write

| The change | Docs |
| --- | --- |
| Creates or alters a rule of the business | Update the page of the subject |
| Adds a service, a store, a flow between parts, or another company | Update the page of the architecture |
| Fixes a bug, renames, or changes the inside of one function | Nothing |

A change usually alters a few lines of one page. When the page does not exist, create it with what you know, and do not invent the rest.

## A page of the business

Write for somebody who does not read code.

```markdown
# Cancellation

- A customer cancels for free up to 24 hours before.
- After that, we charge half of the price.
- The company may forgive the fee.

Example: a visit on Friday at 10:00 is free to cancel until Thursday at 10:00.

Why: a late cancellation leaves the time empty.

Code: `src/services/cancellation_service.rs`. Tests: `tests/cancellation.rs`.
```

## A page of the architecture

```markdown
# Payments

1. The order is saved as pending.
2. We ask the provider to charge, with the id of the order.
3. The webhook says that something changed, and we ask the provider for the status.

Why we ask again: the webhook may arrive twice, late or never.

When the provider is down: the order stays pending, and a command asks again each hour.

Code: `src/services/payment_service.rs`, `src/http/controllers/webhook_controller.rs`.
```

## Rules

- **One subject for each page,** short enough to read in a minute.
- **Only what is true now.** Replace the old rule. Its story is in Git.
- **Only what somebody decided or the code does.** When you do not know, ask: see the skill `athenna-human-in-the-loop`. Never write a guess as a rule.
- **What is still open goes under "Not decided yet",** at the end of the page, as a question. Take it out when somebody answers.
- **Do not repeat the code.** No list of functions, columns or routes.
- **Write in the language of the project.**
- **When the docs and the code disagree,** do not choose alone. Show both, and ask which one is right.

## To document a project that exists

Start with the three subjects that cost the most when they are wrong, usually money, permission and messages to customers. Read the code and the tests, write one page for each, and ask the person to check only the rules that you were not sure of.
