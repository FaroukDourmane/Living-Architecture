import assert from "node:assert/strict";
import { test } from "node:test";
import { areaOf, pathOfId, shortId } from "../src/words.ts";

test("ids are shown by their own name", () => {
  assert.equal(shortId("sym:a/b.ts#Sales.create"), "Sales.create");
  assert.equal(shortId("table:packages/database/SyncAction"), "SyncAction");
  assert.equal(shortId("table:sql:desktop/outbox"), "outbox");
  assert.equal(shortId("file:desktop/src/push.ts"), "push.ts");
  assert.equal(shortId("ext:redis"), "redis");
  assert.equal(shortId("api:backend/GET /sales/:id"), "GET /sales/:id");
  assert.equal(shortId("api:packages/api/GET /sales/:id"), "GET /sales/:id");
});

test("a component belongs to its application", () => {
  assert.equal(areaOf("sym:desktop/src/a.ts#x"), "desktop");
  assert.equal(areaOf("file:packages/shared/src/a.ts"), "packages/shared");
  assert.equal(pathOfId("sym:desktop/src/a.ts#x"), "desktop/src/a.ts");
});
