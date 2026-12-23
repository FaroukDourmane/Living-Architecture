#![allow(clippy::unwrap_used)]

use super::*;

fn facts(path: &str, src: &str) -> FileFacts {
    let f = TypeScript.analyze(path, src);
    assert!(!f.has_errors, "sample must parse");
    f
}

#[test]
fn a_nest_controller_gives_endpoints_with_their_full_path() {
    let f = facts("a.ts", "/** Sells. */\n@Controller('sales')\nexport class A {\n  constructor(private readonly s: SalesService) {}\n  @Get(':id')\n  @Allow('x')\n  one() { return this.s.find(); }\n  @Post()\n  add() {}\n}");
    let routes: Vec<_> = f.endpoints.iter().map(|e| format!("{} {} {}", e.method, e.path, e.handler)).collect();
    assert_eq!(routes, ["GET /sales/:id A.one", "POST /sales A.add"]);
    assert_eq!(f.symbols[0].kind, NodeKind::Controller);
    assert!(f.bindings.iter().any(|b| b.owner == "A" && b.name == "s" && b.ty.as_deref() == Some("SalesService") && b.injected));
    assert!(matches!(&f.calls[0].callee, Callee::Member { root: Root::This, fields, method } if fields == &["s"] && method == "find"));
    assert_eq!(f.calls[0].scope, "A.one");
}

#[test]
fn imports_keep_aliases_and_reexports() {
    let f = facts("a.ts", "import d, { a as b, type C } from './x';\nimport * as n from 'y';\nexport * from './z';\nexport { q as r } from './w';");
    assert_eq!(f.imports[0].names, [("default", "d"), ("a", "b"), ("C", "C")].map(|(a, b)| (a.to_owned(), b.to_owned())));
    assert_eq!(f.imports[1].names[0].0, "*");
    assert!(f.imports[2].reexport && f.imports[3].reexport);
}

#[test]
fn prisma_calls_are_reads_or_writes_and_maps_are_not() {
    let f = facts("a.ts", "async function f(tx: T) { await tx.salesOrder.create({}); await this.prisma.product.findMany(); cache.items.delete(1); }");
    let ops: Vec<_> = f.db_ops.iter().map(|o| (o.model.as_str(), o.write)).collect();
    assert_eq!(ops, [("salesOrder", true), ("product", false)]);
}

#[test]
fn http_calls_read_the_method_and_blank_out_parameters() {
    let f = facts("a.ts", "export const api = { cancel: (id: string) => proxyFetch<X>(`/sales/${id}/cancel?x=1`, { method: \"POST\" }), all: () => client.get('/sales') };");
    let calls: Vec<_> = f.http_calls.iter().map(|c| format!("{} {} {}", c.scope, c.method, c.path)).collect();
    assert_eq!(calls, ["api.cancel POST /sales/:x/cancel", "api.all GET /sales"]);
}

#[test]
fn queued_actions_and_their_handlers_share_a_name() {
    let f = facts("a.ts", "class H { readonly type = 'sale.create'; }\nfunction s(ctx: Ctx) { ctx.outbox.enqueue({ type: ok ? 'sale.create' : 'sale.undo' }); }");
    let m: Vec<_> = f.messages.iter().map(|m| (m.scope.as_str(), m.name.as_str(), m.handles)).collect();
    assert_eq!(m, [("H", "sale.create", true), ("s", "sale.create", false), ("s", "sale.undo", false)]);
}

#[test]
fn embedded_sql_gives_tables_and_prose_does_not() {
    let f = facts("a.ts", "const M = `CREATE TABLE outbox (id TEXT);\nCREATE TABLE IF NOT EXISTS kv (k TEXT)`;\nfunction f() { db.prepare('SELECT * FROM outbox WHERE 1'); log('please update from here'); }");
    let t: Vec<_> = f.sql.iter().map(|s| (s.table.as_str(), s.op)).collect();
    assert_eq!(t, [("outbox", SqlOp::Create), ("kv", SqlOp::Create), ("outbox", SqlOp::Read)]);
    assert_eq!(f.sql[1].line, 2);
}

#[test]
fn typed_raw_queries_parse_and_keep_their_line() {
    let f = facts("a.ts", "async function f(p: P) {\n  const [r] = await p.$queryRaw<{ a: () => number }[]>`\n    SELECT 1 FROM orders`;\n  g(r);\n}");
    assert_eq!((f.sql[0].table.as_str(), f.sql[0].line), ("orders", 3));
    assert!(f.calls.iter().any(|c| matches!(&c.callee, Callee::Name(n) if n == "g")));
}

#[test]
fn one_listener_can_hear_several_events() {
    let f = facts("a.ts", "class L { @OnEvent([SalesEvents.sent, SalesEvents.paid]) on() {} }");
    assert_eq!(f.messages.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["SalesEvents.sent", "SalesEvents.paid"]);
}

#[test]
fn components_are_functions_in_tsx_and_jsx_counts_as_use() {
    let f = facts("a.tsx", "export const Page = memo(() => <Card><div/></Card>);\nexport function useX() {}");
    assert_eq!(f.symbols[0].kind, NodeKind::Component);
    assert_eq!(f.symbols[1].kind, NodeKind::Function);
    assert_eq!(f.calls.iter().filter(|c| c.rule == CallRule::Jsx).count(), 1);
}

#[test]
fn awaited_calls_with_a_type_argument_are_seen() {
    let f = facts("a.ts", "class P { async run() { const { r } = await this.api.json<{ r: string[] }>('/sync/actions', c, { method: 'POST' });\n await load<number>(1); } }");
    assert_eq!((f.http_calls[0].method.as_str(), f.http_calls[0].path.as_str()), ("POST", "/sync/actions"));
    assert!(f.calls.iter().any(|c| matches!(&c.callee, Callee::Name(n) if n == "load")));
}

#[test]
fn names_from_loops_and_catches_hide_functions() {
    let f = facts("a.ts", "function run(list) { for (const format of list) format(); try {} catch (handler) { handler(); } }");
    let hidden: Vec<_> = f.bindings.iter().map(|b| b.name.as_str()).collect();
    assert!(hidden.contains(&"format") && hidden.contains(&"handler"), "{hidden:?}");
}

#[test]
fn a_route_without_a_written_path_is_counted_not_guessed() {
    let f = facts("a.ts", "@Controller({ version: '1' }) class A { @Get(ROUTES.ONE) one() {} @Get(`${X}/b`) b() {} @Get() all() {} }\n@Controller(PATH) class B { @Get('x') x() {} }");
    let routes: Vec<_> = f.endpoints.iter().map(|e| (e.path.as_str(), e.handler.as_str())).collect();
    assert_eq!(routes, [("/", "A.all")]);
    assert_eq!(f.unread_routes, 3);
}

#[test]
fn a_namespace_export_offers_one_name() {
    let f = facts("a.ts", "export * as ns from './x';");
    assert_eq!(f.imports[0].names, [("*".to_owned(), "ns".to_owned())]);
}

#[test]
fn endless_nesting_is_refused_instead_of_crashing() {
    let source = format!("const a = {};", vec!["'a'"; 60_000].join(" + "));
    assert!(TypeScript.analyze("a.ts", &source).has_errors);
}
