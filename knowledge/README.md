# Knowledge

One folder per project, named after its repository folder in lower case, with `records.json` and `flows.json`. Both are optional. Git ignores these folders, because they quote the project they describe.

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

`kind` is `decision`, `policy`, `business_rule`, `invariant` or `constraint`.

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
