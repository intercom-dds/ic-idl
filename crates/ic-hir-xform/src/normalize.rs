// Copyright 2025 KONGSBERG
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice,
//    this list of conditions and the following disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice,
//    this list of conditions and the following disclaimer in the documentation
//    and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors
//    may be used to endorse or promote products derived from this software
//    without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
// ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
// WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
// FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
// DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
// CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
// OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
// OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::collections::{HashMap, HashSet};

use ic_hir::hir::{
    Ann, Attribute, BitsetTy, Def, DefId, DefKind, InterfaceTy, Numeric, ProtoTy, StructTy, Ty,
    TyKind, ValueTy,
};
use ic_hir::visit::{self, Visitor};
use ic_hir::{Context, ResolvedGraph};

/// Validates that the HIR is consistent and that all relationships are
/// correct. This is meant as a last-effort check to catch bad transformations.
///
/// # Panics
///
/// Panics if the HIR is found to be in an inconsistent state.
pub fn normalize(hir: &ResolvedGraph) {
    let _span = tracing::debug_span!("xform", name = "normalize").entered();
    tracing::debug!("validating HIR");

    if let Err(errors) = validate_hir(hir) {
        panic!("HIR validation failed:\n{}", errors.join("\n"));
    }
}

fn validate_hir(hir: &ResolvedGraph) -> Result<(), Vec<String>> {
    let mut errors = vec![];
    validate_references(hir, &mut errors);
    validate_parent_relationships(hir, &mut errors);
    validate_definition_lists(hir, &mut errors);
    validate_scope_relationships(hir, &mut errors);

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn validate_parent_relationships(hir: &ResolvedGraph, errors: &mut Vec<String>) {
    let mut containment: HashMap<DefId, HashSet<DefId>> = HashMap::new();
    for (def_id, def) in &hir.context.definitions {
        let children: &[DefId] = match &def.kind {
            DefKind::Module(m) => &m.definitions,
            DefKind::Interface(i) => &i.definitions,
            DefKind::Valuetype(v) => &v.definitions,
            DefKind::Annotation(a) => &a.types,
            DefKind::Enum(e) => &e.fields,
            _ => continue,
        };
        containment.insert(def_id, children.iter().copied().collect());
    }

    for (def_id, def) in &hir.context.definitions {
        if let Some(parent_id) = def.parent {
            let parent_def = hir.context.definitions.get(parent_id);

            let is_bitmask_flag = if let DefKind::Const(c) = &def.kind {
                if let TyKind::Adt(type_id) = &c.ty.kind {
                    matches!(
                        &hir.context.definitions.get(*type_id).kind,
                        DefKind::Bitmask(_)
                    )
                } else {
                    false
                }
            } else {
                false
            };

            let is_contained = if is_bitmask_flag {
                true
            } else {
                containment
                    .get(&parent_id)
                    .is_some_and(|set| set.contains(&def_id))
                    || matches!(parent_def.kind, DefKind::Bitmask(_))
                    || !matches!(
                        parent_def.kind,
                        DefKind::Module(_)
                            | DefKind::Interface(_)
                            | DefKind::Valuetype(_)
                            | DefKind::Annotation(_)
                            | DefKind::Enum(_)
                    )
            };

            if !is_contained {
                errors.push(format!(
                    "Definition '{}' claims parent '{}' but parent doesn't contain it",
                    def.ident.name, parent_def.ident.name
                ));
            }
        }
    }
}

fn validate_definition_lists(hir: &ResolvedGraph, errors: &mut Vec<String>) {
    for (def_id, def) in &hir.context.definitions {
        let children = match &def.kind {
            DefKind::Module(m) => &m.definitions[..],
            DefKind::Interface(i) => &i.definitions[..],
            DefKind::Valuetype(v) => &v.definitions[..],
            _ => continue,
        };

        for &child_id in children {
            let child_def = hir.context.definitions.get(child_id);
            if child_def.parent != Some(def_id) {
                errors.push(format!(
                    "{} '{}' contains '{}' but child has different parent",
                    def.kind.kind_name(),
                    def.ident.name,
                    child_def.ident.name
                ));
            }
        }
    }
}

fn validate_scope_relationships(hir: &ResolvedGraph, errors: &mut Vec<String>) {
    for scope in &hir.context.scopes.scopes {
        if let Some(def_id) = scope.def_id {
            let def = hir.context.definitions.get(def_id);
            if !matches!(
                def.kind,
                DefKind::Module(_)
                    | DefKind::Interface(_)
                    | DefKind::Valuetype(_)
                    | DefKind::Union(_)
                    | DefKind::Enum(_)
                    | DefKind::Bitmask(_)
                    | DefKind::Bitset(_)
                    | DefKind::Annotation(_)
            ) {
                errors.push(format!(
                    "'{}' ({}) has a scope but should not",
                    def.ident.name,
                    def.kind.kind_name(),
                ));
            }
        }
    }
}

struct References<'a> {
    context: &'a Context,
    owner: Option<DefId>,
    reachable: HashSet<DefId>,
    references: Vec<(Option<DefId>, DefId)>,
}

impl References<'_> {
    fn refer(&mut self, target: DefId) {
        self.references.push((self.owner, target));
    }
}

impl<'a> Visitor<'a> for References<'a> {
    fn context(&self) -> &'a Context {
        self.context
    }

    fn visit_def(&mut self, def: &'a Def) {
        self.reachable.insert(def.id);

        let owner = self.owner.replace(def.id);
        visit::walk_def(self, def);
        self.owner = owner;
    }

    fn visit_struct(&mut self, _def: &'a Def, data: &'a StructTy) {
        if let Some(parent) = &data.parent {
            self.refer(parent.def_id);
        }

        visit::walk_struct(self, data);
    }

    fn visit_bitset(&mut self, _def: &'a Def, data: &'a BitsetTy) {
        if let Some(parent) = &data.parent {
            self.refer(parent.def_id);
        }

        visit::walk_bitset(self, data);
    }

    fn visit_interface(&mut self, def: &'a Def, data: &'a InterfaceTy) {
        for parent in &data.parents {
            self.refer(parent.def_id);
        }

        visit::walk_interface(self, def, data);
    }

    fn visit_valuetype(&mut self, def: &'a Def, data: &'a ValueTy) {
        for base in data.parent.iter().chain(&data.supports) {
            self.refer(base.def_id);
        }

        visit::walk_valuetype(self, def, data);
    }

    fn visit_proto(&mut self, proto: &'a ProtoTy) {
        for raise in &proto.raises {
            self.refer(raise.def_id);
        }

        visit::walk_proto(self, proto);
    }

    fn visit_attribute(&mut self, attr: &'a Attribute) {
        for raise in attr.getraises.iter().chain(&attr.setraises) {
            self.refer(raise.def_id);
        }

        visit::walk_attribute(self, attr);
    }

    fn visit_annotation(&mut self, ann: &'a Ann) {
        if let Some(id) = ann.def_id {
            self.refer(id);
        }

        for ty in ann.args.iter().filter_map(|arg| arg.ty.as_ref()) {
            self.visit_ty(ty);
        }

        visit::walk_annotation(self, ann);
    }

    fn visit_ty(&mut self, ty: &'a Ty) {
        if let TyKind::Adt(id) = ty.kind {
            self.refer(id);
        }

        visit::walk_ty(self, ty);
    }

    fn visit_numeric(&mut self, num: &'a Numeric) {
        match num {
            Numeric::Const(id) => self.refer(*id),
            Numeric::Struct { ty, .. } | Numeric::Union { ty, .. } => self.refer(*ty),
            Numeric::Array { ty, .. } | Numeric::Sequence { ty, .. } => self.visit_ty(ty),
            Numeric::Map { key, value, .. } => {
                self.visit_ty(key);
                self.visit_ty(value);
            }
            _ => {}
        }

        visit::walk_numeric(self, num);
    }
}

fn validate_references(hir: &ResolvedGraph, errors: &mut Vec<String>) {
    let ctx = &hir.context;
    let mut visitor = References {
        context: ctx,
        owner: None,
        reachable: HashSet::new(),
        references: vec![],
    };

    for &id in hir.order.iter().chain(&hir.builtin_order) {
        visitor.visit_def(ctx.type_of(id));
    }

    let mut reported = HashSet::new();
    for reference in visitor.references {
        let (owner, target) = reference;
        if visitor.reachable.contains(&target) || !reported.insert(reference) {
            continue;
        }

        let owner = owner.map_or("<root>", |owner| ctx.type_of(owner).ident.name.as_str());
        errors.push(format!(
            "'{}' refers to '{}' which is not part of the tree",
            owner,
            ctx.type_of(target).ident.name
        ));
    }
}
