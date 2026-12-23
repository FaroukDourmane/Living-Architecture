import assert from "node:assert/strict";
import { test } from "node:test";
import { centred, labelPoint, lanes, pathOf } from "../src/geometry.ts";

test("a flow has one lane per application and one column per step", () => {
  const drawn = lanes([{ node: "a", area: "pos" }, { node: "b", area: "server" }, { node: "c", area: "pos" }]);
  assert.deepEqual(drawn.lanes.map((l) => l.name), ["pos", "server"]);
  assert.ok(drawn.boxes.get("a")!.x < drawn.boxes.get("b")!.x && drawn.boxes.get("b")!.x < drawn.boxes.get("c")!.x);
  assert.equal(drawn.lines.size, 2);
});

test("a component used twice keeps its first place and still gets its line", () => {
  const drawn = lanes([{ node: "a", area: "pos" }, { node: "b", area: "pos" }, { node: "a", area: "pos" }]);
  assert.equal(drawn.boxes.size, 2);
  assert.ok(drawn.lines.get("step-2")!.points.length > 1);
});

test("a flow without steps draws nothing", () => {
  assert.equal(lanes([]).boxes.size, 0);
  assert.equal(pathOf([]), "");
  assert.equal(labelPoint([]), null);
});

test("a label sits on the longest stretch", () => {
  assert.deepEqual(labelPoint([{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 10, y: 100 }]), { x: 10, y: 50 });
});

test("the camera shows no emptiness past the ends of a large drawing", () => {
  assert.equal(centred(0, 1000, 3000, 1), 40);
  assert.equal(centred(3000, 1000, 3000, 1), 1000 - 3000 - 40);
  assert.equal(centred(50, 1000, 200, 1), 400, "a small drawing is centred whole");
});
