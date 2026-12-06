# Contacts by uid on Stalwart 1.1.0 (probed 2026-12-07, local test server, user tester)

- `ContactCard/query` with `"filter": {"uid": "urn:uuid:probe-uid-1"}` returned exactly the card made
  with that uid; an unknown uid returned `"ids": []`. The assistant still reads the card it names
  and compares its `uid` before believing it (`Connection::contact_with_uid`).
- A card read whole with `ContactCard/get` and created again with only `id` removed was accepted and
  kept its `uid` (emulator run: the assistant's delete of a contact, then Undo, gave a new id and the
  same uid, name, mail, phone and note).
- A failed lookup counts as "not found": the create goes ahead, and after a failed create the
  lookup runs once more.
- Stalwart 1.1.0 refuses a second card with a uid that is taken: notCreated invalidProperties "Contact with UID ... already exists with id x." (probed 2026-12-07).
