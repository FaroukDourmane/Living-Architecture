//! Finds what a name in a file refers to, by following imports, re-exports and types.

use super::Facts;
use crate::resolve::{ModuleResolver, Target};
use crate::{Callee, Root};
use std::collections::{HashMap, HashSet};

/// A symbol in a file. `*` stands for the file as a whole.
pub type Place = (String, String);

const MAX_HOPS: usize = 10;

pub struct Names<'a> {
    facts: &'a Facts,
    modules: &'a ModuleResolver<'a>,
    symbols: HashMap<&'a str, HashSet<&'a str>>,
    /// (file, owner, name) → its type; `None` when unknown or declared more than one way.
    bindings: HashMap<(&'a str, &'a str, &'a str), Option<&'a str>>,
    /// (file, local name) → (module it came from, its name there)
    imported: HashMap<(&'a str, &'a str), (&'a str, &'a str)>,
    extends: HashMap<(&'a str, &'a str), &'a str>,
}

impl<'a> Names<'a> {
    pub fn new(facts: &'a Facts, modules: &'a ModuleResolver<'a>) -> Self {
        let mut names = Self {
            facts,
            modules,
            symbols: HashMap::new(),
            bindings: HashMap::new(),
            imported: HashMap::new(),
            extends: HashMap::new(),
        };
        for (file, f) in facts {
            names.symbols.insert(file, f.symbols.iter().map(|s| s.path.as_str()).collect());
            for b in &f.bindings {
                let ty = b.ty.as_deref();
                names
                    .bindings
                    .entry((file, &b.owner, &b.name))
                    .and_modify(|seen| {
                        if *seen != ty {
                            *seen = None;
                        }
                    })
                    .or_insert(ty);
            }
            for i in f.imports.iter().filter(|i| !i.reexport || file.ends_with(".rs")) {
                for (name, local) in &i.names {
                    names.imported.insert((file, local), (&i.spec, name));
                }
            }
            for h in f.heritage.iter().filter(|h| !h.implements) {
                names.extends.insert((file, &h.class), &h.target);
            }
        }
        names
    }

    pub fn has(&self, file: &str, symbol: &str) -> bool {
        self.symbols.get(file).is_some_and(|s| s.contains(symbol))
    }

    /// The type declared for a name, looked up in its owner.
    pub fn binding(&self, file: &str, owner: &str, name: &str) -> Option<Option<&'a str>> {
        self.bindings.get(&(file, owner, name)).copied()
    }

    /// What a module offers under a name, through any chain of re-exports.
    pub fn export(&self, file: &str, name: &str) -> Option<Place> {
        self.export_from(file, name, MAX_HOPS, &mut HashSet::new())
    }

    fn export_from(&self, file: &str, name: &str, hops: usize, seen: &mut HashSet<String>) -> Option<Place> {
        if name == "*" {
            return Some((file.to_owned(), "*".to_owned()));
        }
        if self.has(file, name) {
            return Some((file.to_owned(), name.to_owned()));
        }
        if hops == 0 || !seen.insert(format!("{file}#{name}")) {
            return None;
        }
        let imports = &self.facts.get(file)?.imports;
        for i in imports.iter().filter(|i| i.reexport) {
            for (source, public) in &i.names {
                let wanted = if public == name { source } else if public == "*" { name } else { continue };
                // An empty module is this file: `export { a as b }`, `export default a`.
                if i.spec.is_empty() && !file.ends_with(".rs") {
                    if let Some(found) = self.local_from(file, wanted, hops - 1, seen) {
                        return Some(found);
                    }
                    continue;
                }
                if let Target::File(next) = self.modules.resolve(file, &i.spec) {
                    if let Some(found) = self.export_from(&next, wanted, hops - 1, seen) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }

    /// What a name means at the top level of a file.
    pub fn local(&self, file: &str, name: &str) -> Option<Place> {
        self.local_from(file, name, MAX_HOPS, &mut HashSet::new())
    }

    fn local_from(&self, file: &str, name: &str, hops: usize, seen: &mut HashSet<String>) -> Option<Place> {
        if self.has(file, name) {
            return Some((file.to_owned(), name.to_owned()));
        }
        let (spec, source) = self.imported.get(&(file, name))?;
        match self.modules.resolve(file, spec) {
            Target::File(next) => self.export_from(&next, source, hops, seen),
            _ => None,
        }
    }

    /// The symbol a call reaches, or `None` when the code alone does not settle it.
    pub fn callee(&self, file: &str, scope: &str, callee: &Callee) -> Option<Place> {
        match callee {
            Callee::Name(name) => {
                if self.binding(file, scope, name).is_some() {
                    return None;
                }
                self.local(file, name).filter(|(_, s)| s != "*")
            }
            Callee::Member { root, fields, method } => {
                let mut at = self.root(file, scope, root)?;
                for field in fields {
                    at = self.field(&at, field)?;
                }
                if at.1 == "*" {
                    return self.export(&at.0, method);
                }
                self.member(&at, method)
            }
        }
    }

    fn root(&self, file: &str, scope: &str, root: &Root) -> Option<Place> {
        match root {
            Root::This => {
                let class = scope.split('.').next().filter(|c| !c.is_empty())?;
                Some((file.to_owned(), class.to_owned()))
            }
            Root::Name(name) => match self.binding(file, scope, name).or_else(|| self.binding(file, "", name)) {
                Some(ty) => self.local(file, ty?),
                None => self.local(file, name).or_else(|| self.rust_path(file, name)),
            },
        }
    }

    /// `la_git::open()` or `crate::store::Store::open()` names its module in the call itself.
    fn rust_path(&self, file: &str, path: &str) -> Option<Place> {
        if !file.ends_with(".rs") {
            return None;
        }
        let (first, rest) = path.split_once("::").map_or((path, None), |(f, r)| (f, Some(r)));
        let from = match self.imported.get(&(file, first)) {
            Some(("", name)) => (*name).to_owned(),
            Some((spec, name)) => format!("{spec}::{name}"),
            None => match self.modules.resolve(file, first) {
                Target::File(_) => first.to_owned(),
                _ => format!("self::{first}"),
            },
        };
        let full = rest.map_or_else(|| from.clone(), |r| format!("{from}::{r}"));
        let Target::File(found) = self.modules.resolve(file, &full) else { return None };
        if names_module(&full, &found) {
            return (found != file).then(|| (found, "*".to_owned()));
        }
        let (module, ty) = full.rsplit_once("::")?;
        if names_module(module, &found) { self.export(&found, ty) } else { None }
    }

    fn field(&self, owner: &Place, field: &str) -> Option<Place> {
        self.up(owner, |file, class| self.binding(file, class, field).map(|ty| self.local(file, ty?)))?
    }

    fn member(&self, owner: &Place, method: &str) -> Option<Place> {
        self.up(owner, |file, class| {
            let path = format!("{class}.{method}");
            self.has(file, &path).then(|| (file.to_owned(), path))
        })
    }

    /// The classes a class extends, nearest first.
    pub fn bases(&self, file: &str, class: &str) -> Vec<Place> {
        let mut found = Vec::new();
        let mut at = (file.to_owned(), class.to_owned());
        while found.len() < MAX_HOPS {
            let Some(base) = self.extends.get(&(at.0.as_str(), at.1.as_str())).and_then(|b| self.local(&at.0, b)) else { break };
            found.push(base.clone());
            at = base;
        }
        found
    }

    /// Asks a class, then the classes it extends.
    fn up<T>(&self, owner: &Place, ask: impl Fn(&str, &str) -> Option<T>) -> Option<T> {
        let mut at = owner.clone();
        for _ in 0..MAX_HOPS {
            if let Some(found) = ask(&at.0, &at.1) {
                return Some(found);
            }
            let base = self.extends.get(&(at.0.as_str(), at.1.as_str()))?;
            at = self.local(&at.0, base)?;
        }
        None
    }
}

/// The resolver answers with the deepest file along a path; this tells whether the path
/// ends there or goes on into it.
fn names_module(path: &str, file: &str) -> bool {
    let Some((_, last)) = path.rsplit_once("::") else { return true };
    let stem = file.trim_end_matches(".rs");
    let (dir, name) = stem.rsplit_once('/').unwrap_or(("", stem));
    let name = if matches!(name, "mod" | "lib" | "main") { dir.rsplit('/').next().unwrap_or("") } else { name };
    last == "super" || last == name
}
