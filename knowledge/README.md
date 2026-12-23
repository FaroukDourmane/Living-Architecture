# Knowledge

One folder per project, named after its repository folder in lower case, with `records.json` and `flows.json`. Both are optional. Git ignores these folders, because they quote the project they describe.

Records can be written, edited, confirmed and deleted in the window, or in the file by hand. Flows are written by hand. After a change by hand, the window shows it at its next refresh.

What the window does to `records.json`:

- It changes only the record in question and keeps fields it does not know.
- It keeps the version before the last save as `records.previous.json`.
- It saves nothing when the file has a mistake, or when the record was changed in the file meanwhile.

A record in `records.json`:

```json
[
  {
    "id": "no-duplicate-orders",
    "kind": "invariant",
    "status": "confirmed",
    "title": "An order is never created twice",
    "statement": "The id made by the client is the server's idempotency key.",
    "affects": ["file:api/src/orders.service.ts"],
    "sources": [{ "file": "docs/orders.md", "quote": "words that stand in that file" }]
  }
]
```

`kind` is `decision`, `policy`, `business_rule`, `invariant` or `constraint`. `status` is `suggested` or `confirmed`; the window confirms a record only when it has a source and every quote is found. `reason` and `alternatives` are optional. The window makes the `id` from the first title and never changes it, because flows refer to it.

A flow in `flows.json`:

```json
[
  {
    "id": "order",
    "title": "An order is placed",
    "summary": "What happens after the customer confirms.",
    "steps": [
      {
        "title": "The order is saved",
        "detail": "The service stores it and its lines together.",
        "node": "sym:api/src/orders.service.ts#OrdersService.create",
        "records": ["no-duplicate-orders"],
        "on_failure": "Nothing is saved."
      }
    ]
  }
]
```

`la-cli <repository> check` tells whether every quote and component is still there.
