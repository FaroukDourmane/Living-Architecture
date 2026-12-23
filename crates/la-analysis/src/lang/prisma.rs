use super::common::clean_doc;
use super::LanguageAnalyzer;
use crate::*;
use la_graph::NodeKind;

/// Prisma schemas are line based, so reading `model` blocks needs no grammar.
pub struct Prisma;

impl LanguageAnalyzer for Prisma {
    fn name(&self) -> &'static str {
        "prisma"
    }

    fn accepts(&self, path: &str) -> bool {
        path.ends_with(".prisma")
    }

    fn analyze(&self, _: &str, source: &str) -> FileFacts {
        let mut facts = FileFacts::default();
        let mut open: Option<usize> = None;
        let mut doc = String::new();
        for (i, raw) in source.lines().enumerate() {
            let (n, l) = (i as u32 + 1, raw.trim());
            if let Some(at) = open {
                if l.starts_with('}') {
                    facts.symbols[at].end_line = n;
                    open = None;
                } else if l.contains("@relation(") && l.contains("fields:") {
                    // The side that holds the foreign key; the other side is only a view of it.
                    if let Some(ty) = l.split_whitespace().nth(1) {
                        let from = facts.symbols[at].path.clone();
                        facts.relations.push(Relation { from, to: ty.trim_end_matches(['?', '[', ']']).to_owned(), line: n });
                    }
                }
                continue;
            }
            if l.starts_with("///") {
                doc.push_str(l);
                doc.push('\n');
                continue;
            }
            if let Some(name) = l.strip_prefix("model ").and_then(|r| r.split([' ', '{']).next()) {
                open = Some(facts.symbols.len());
                facts.symbols.push(Symbol {
                    path: name.to_owned(),
                    kind: NodeKind::Table,
                    line: n,
                    end_line: n,
                    doc: clean_doc(&doc),
                    tech: Some("Prisma model".into()),
                });
            }
            doc.clear();
        }
        facts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_and_foreign_keys_are_read() {
        let f = Prisma.analyze("a.prisma", "/// A sale.\nmodel Sale {\n  id String @id\n  customerId String?\n  customer Customer? @relation(fields: [customerId], references: [id])\n  lines Line[]\n}\nenum X {\n A\n}\n");
        assert_eq!(f.symbols.len(), 1);
        assert_eq!(f.symbols[0].doc.as_deref(), Some("A sale."));
        assert_eq!(f.symbols[0].end_line, 7);
        assert_eq!((f.relations.len(), f.relations[0].to.as_str()), (1, "Customer"));
    }
}
