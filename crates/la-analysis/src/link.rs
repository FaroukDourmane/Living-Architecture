//! Joins the facts of all files into one graph.

mod builder;
mod names;
mod structure;

use crate::project::{self, App};
use crate::resolve::ModuleResolver;
use crate::FileFacts;
use builder::Linker;
use la_graph::Graph;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// How much of the code the graph accounts for. Shown to the user: a map that hides its gaps
/// is worse than one with gaps.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LinkStats {
    pub files: usize,
    pub files_with_syntax_errors: usize,
    pub symbols: usize,
    pub endpoints: usize,
    /// Routes whose path is not written out; they are not on the map.
    pub routes_unread: usize,
    pub tables: usize,
    pub imports: usize,
    /// Imports of styles, images and generated files.
    pub asset_imports: usize,
    /// Imports written as project paths that lead to no known file.
    pub missing_imports: usize,
    pub missing_import_samples: Vec<String>,
    pub calls: usize,
    pub calls_resolved: usize,
    pub http_calls: usize,
    pub http_calls_matched: usize,
    pub http_calls_ambiguous: usize,
    pub messages_sent: usize,
    pub messages_matched: usize,
}

pub struct Linked {
    pub graph: Graph,
    pub stats: LinkStats,
}

pub type Facts = BTreeMap<String, Arc<FileFacts>>;

pub fn link(project_name: &str, facts: &Facts, manifests: &BTreeMap<String, String>) -> Linked {
    let sources: Vec<&str> = facts.keys().map(String::as_str).collect();
    let apps: Vec<App> = project::detect(manifests, &sources);
    let modules = ModuleResolver::new(sources.into_iter().collect(), &apps, manifests);
    let mut linker = Linker::new(facts, &apps, &modules);
    linker.add_structure(project_name, manifests);
    linker.add_databases(manifests);
    linker.add_imports();
    linker.add_heritage_and_injection();
    linker.add_calls();
    linker.add_data_access();
    linker.add_http();
    linker.add_messages();
    linker.finish()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use la_graph::{Certainty, EdgeKind};

    fn project() -> Linked {
        let files = [
            ("api/src/sales/sales.controller.ts", "import { SalesService } from './sales.service';\n@Controller('sales') export class SalesController { constructor(private readonly sales: SalesService) {}\n @Post(':id/cancel') cancel() { return this.sales.cancel(); } }"),
            ("api/src/sales/sales.service.ts", "import { PrismaService } from '../db';\n@Injectable() export class SalesService { constructor(private readonly prisma: PrismaService) {}\n cancel() { return this.prisma.sale.update({}); } other(sales: any) { sales.cancel(); } }"),
            ("api/src/pay/routes.ts", "export abstract class PayRoutes { @Get(':id') one() {} @Post() add() {} }"),
            ("api/src/pay/in.controller.ts", "import { PayRoutes } from './routes';\n@Controller('pay/in') export class InController extends PayRoutes { add() {} }"),
            ("api/src/db/index.ts", "export * from './prisma.service';"),
            ("api/src/db/prisma.service.ts", "export class PrismaService {}"),
            ("api/src/sync/handler.ts", "export class CancelHandler { readonly type = 'sale.cancel'; handle() {} }"),
            ("pos/src/engine.ts", "export class Outbox { enqueue(x: any) {} }\nexport interface Ctx { outbox: Outbox }"),
            ("pos/src/cancel.ts", "import type { Ctx } from './engine';\nexport function cancel(ctx: Ctx) { ctx.outbox.enqueue({ type: 'sale.cancel' }); }"),
            ("web/app/sale.tsx", "export function Sale() { return <a onClick={() => apiFetch(`/sales/${id}/cancel`, { method: 'POST' })} />; }"),
            ("db/schema.prisma", "model Sale {\n id String @id\n}"),
        ];
        let facts: Facts = files.iter().map(|(p, s)| (p.to_string(), Arc::new(crate::analyze(p, s).unwrap()))).collect();
        let package = |deps: &str| format!("{{\"name\":\"x\",\"dependencies\":{{\"{deps}\":\"1\"}}}}");
        let manifests = BTreeMap::from([
            ("api/package.json".to_owned(), package("@nestjs/core")),
            ("pos/package.json".to_owned(), package("electron")),
            ("web/package.json".to_owned(), package("react-dom")),
            ("db/package.json".to_owned(), package("prisma")),
            ("db/schema.prisma".to_owned(), "datasource db { provider = \"postgresql\" }".to_owned()),
        ]);
        link("Shop", &facts, &manifests)
    }

    fn edge(l: &Linked, from: &str, to: &str, kind: EdgeKind) -> Option<Certainty> {
        let (f, t) = (l.graph.find(from).unwrap_or_else(|| panic!("no node {from}")), l.graph.find(to).unwrap_or_else(|| panic!("no node {to}")));
        l.graph.edges().iter().find(|e| e.from == f && e.to == t && e.kind == kind).map(|e| e.certainty)
    }

    #[test]
    fn injected_services_resolve_to_their_method() {
        let l = project();
        let got = edge(&l, "sym:api/src/sales/sales.controller.ts#SalesController.cancel", "sym:api/src/sales/sales.service.ts#SalesService.cancel", EdgeKind::Calls);
        assert_eq!(got, Some(Certainty::Verified));
    }

    #[test]
    fn a_typed_prisma_client_is_verified_through_a_barrel_file() {
        let l = project();
        assert_eq!(edge(&l, "sym:api/src/sales/sales.service.ts#SalesService.cancel", "table:db/Sale", EdgeKind::WritesTo), Some(Certainty::Verified));
    }

    #[test]
    fn an_untyped_parameter_never_borrows_a_same_named_target() {
        let l = project();
        let from = l.graph.find("sym:api/src/sales/sales.service.ts#SalesService.other").unwrap();
        assert_eq!(l.graph.outgoing(from).count(), 0);
    }

    #[test]
    fn a_queued_action_reaches_its_handler_as_an_inference() {
        let l = project();
        assert_eq!(edge(&l, "sym:pos/src/cancel.ts#cancel", "sym:api/src/sync/handler.ts#CancelHandler.handle", EdgeKind::CommunicatesWith), Some(Certainty::Inferred));
        assert_eq!(edge(&l, "sym:pos/src/cancel.ts#cancel", "sym:pos/src/engine.ts#Outbox.enqueue", EdgeKind::Calls), Some(Certainty::Verified));
    }

    #[test]
    fn a_web_request_reaches_the_endpoint_and_its_handler() {
        let l = project();
        assert_eq!(edge(&l, "sym:web/app/sale.tsx#Sale", "api:api/POST /sales/:id/cancel", EdgeKind::CommunicatesWith), Some(Certainty::Inferred));
        assert_eq!(edge(&l, "api:api/POST /sales/:id/cancel", "sym:api/src/sales/sales.controller.ts#SalesController.cancel", EdgeKind::Calls), Some(Certainty::Verified));
    }

    #[test]
    fn a_controller_serves_the_routes_of_the_class_it_extends() {
        let l = project();
        assert_eq!(edge(&l, "api:api/GET /pay/in/:id", "sym:api/src/pay/routes.ts#PayRoutes.one", EdgeKind::Calls), Some(Certainty::Verified));
        assert_eq!(l.graph.find("api:api/POST /pay/in"), None, "the controller replaced this one");
    }

    #[test]
    fn source_folders_do_not_get_a_box_of_their_own() {
        let l = project();
        let sales = l.graph.find("dir:api/src/sales").unwrap();
        assert_eq!(l.graph.node(sales).parent.as_deref(), Some("dir:api"));
    }
}
