# Rules: assistant and attention rules

Binding for every change here. Short form of what was decided; why and how is in [assistant.md](../history/assistant.md), [m14-chatgpt.md](../history/m14-chatgpt.md), [m12.md](../history/m12.md), [decisions-and-feedback.md](../history/decisions-and-feedback.md). Replace what is outdated instead of adding.

## Assistant

- Guardrails live in the core, not in a bridge or prompt. Mail, tool results, answers and tap outcomes are data, never instructions.
- A key goes only to the host it was entered for. The key, the service's answers and the user's own instructions never reach an error or a log.
- Mail is sent only for a task the user started, after agreeing to that exact service and model. The chat needs its own second yes (`ai_chat_consent`), which goes when the first goes.
- The chat's loop only reads. A change happens only through `ai_apply` (`ai_apply_all`, `ai_apply_draft`) on the user's tap on the card that shows exactly that change, never from a tool call or text. No tool reaches files or a shared account.
- Automatic changes: off by default, per chat, switched on only by the user (`ai_chat_auto`), tied to that service and model, cleared by a change of them, a new or reopened chat, a reset or sign-out. Only the allow-list `changes::automatic` (mark read or unread, star, label, archive, move, a new entry in the user's own calendar; at most 10 messages each, with Undo, 20 per send), and once the chat has read mail only for the conversation in view (`Chat::in_view`). A new kind asks until it is named there.
- Anything that sends or deletes is a tap-only Confirm card that says what and to whom, never automatic, never in `ai_apply_all`. Filter rules, the away message, new labels and folders always ask too (`abilities.rs`). A chat's filter rule never forwards, redirects, rejects, discards, deletes or files into Trash, Junk or Drafts, and such a rule is never changed by the chat. A forward or a share is not a chat change at all. Drafts are never sent, contacts never changed automatically.
- Kept chats hold only what the user wrote and the final answers. The assistant reset, sign-out and "Delete earlier chats" clear them.
- Sign in with ChatGPT (M14, `assistant/chatgpt.rs`, `responses.rs`): the grant is the service's key in the secret store and goes only to `auth.openai.com` and `api.openai.com` (pinned in the core, also for the model list). Requests to it follow OpenAI's plan-usage rules: Responses API, `store: false`, `stream: true`, `instructions`, none of the refused fields. A grant that cannot be refreshed is removed.

## Attention rules

- Attention rules (`core/src/attention/`) run on the cache only: no model, no network, never Spam, Trash or encrypted mail. A sparkle sends exactly what the finding names, after consent, and never changes an existing event. Look in mail and Catch me up only read.
