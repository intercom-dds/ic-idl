// Copyright 2026 KONGSBERG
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

//! Coerce @default annotation values to match their target member types.
//!
//! Initializer lists are shaped during lowering, where the member type is
//! known. Scalars are evaluated without a target type, so this transformation
//! coerces the values that only a type can resolve: a float literal for a
//! `float` member, and an integer literal for an enum member.

use std::collections::HashMap;

use ic_hir::fold::Fold;
use ic_hir::hir::{
    Ann, AnnotationTy, Def, DefFlags, DefId, DefKind, Member, Numeric, Ty, TyKind, UnionTy, Variant,
};
use ic_hir::{Context, ResolvedGraph};
use ic_hir_analysis::constraint::{BoundSource, ConstraintKind, constraint_kind_of_def};
use ic_hir_analysis::numeric::{coerce, integer_value};
use tracing::{debug, debug_span};

struct ValueAnnotation {
    bound: Option<ConstraintKind>,
    params: Vec<String>,
}

struct DefaultAnnotation {
    enum_fields: HashMap<DefId, Vec<(i128, DefId)>>,
    typedef_targets: HashMap<DefId, TyKind>,
    const_values: HashMap<DefId, Numeric>,
    value_annotations: HashMap<DefId, ValueAnnotation>,
}

impl DefaultAnnotation {
    fn new(context: &Context) -> Self {
        let mut enum_fields = HashMap::new();
        let mut typedef_targets = HashMap::new();
        let mut const_values = HashMap::new();
        let mut value_annotations = HashMap::new();

        for (def_id, def) in &context.definitions {
            match &def.kind {
                DefKind::Enum(enum_ty) => {
                    enum_fields.insert(def_id, Self::collect_enum_fields(context, enum_ty));
                }
                DefKind::Alias(alias_ty) => {
                    let resolved = context.resolve_ty(&alias_ty.ty);
                    typedef_targets.insert(def_id, resolved.kind.clone());
                }
                DefKind::Const(const_ty) => {
                    const_values.insert(def_id, const_ty.value.clone());
                }
                DefKind::Annotation(annotation_ty) => {
                    let bound = constraint_kind_of_def(def).filter(|kind| kind.is_numeric_bound());
                    let is_default =
                        def.flags.contains(DefFlags::IS_BUILTIN) && def.ident.name == "default";
                    if bound.is_some() || is_default {
                        let params = annotation_ty
                            .params
                            .iter()
                            .map(|param| param.ident.name.clone())
                            .collect();
                        value_annotations.insert(def_id, ValueAnnotation { bound, params });
                    }
                }
                _ => {}
            }
        }

        Self {
            enum_fields,
            typedef_targets,
            const_values,
            value_annotations,
        }
    }

    fn collect_enum_fields(context: &Context, enum_ty: &ic_hir::hir::EnumTy) -> Vec<(i128, DefId)> {
        enum_ty
            .fields
            .iter()
            .filter_map(|&field_id| {
                let field_def = context.type_of(field_id);
                if let DefKind::Const(const_ty) = &field_def.kind {
                    integer_value(&const_ty.value).map(|v| (v, field_id))
                } else {
                    None
                }
            })
            .collect()
    }

    fn resolve_ty_kind<'a>(&'a self, ty: &'a TyKind) -> &'a TyKind {
        if let TyKind::Adt(def_id) = ty
            && let Some(resolved) = self.typedef_targets.get(def_id)
        {
            return self.resolve_ty_kind(resolved);
        }
        ty
    }

    fn coerce_numeric(
        &self,
        value: &Numeric,
        target_ty: &Ty,
        bound: Option<(BoundSource, bool)>,
    ) -> Option<Numeric> {
        match self.resolve_ty_kind(&target_ty.kind) {
            TyKind::Primitive(primitive) => match bound {
                Some((source, exclusive)) => source.coerce(value, *primitive, exclusive),
                None => coerce(value, *primitive),
            },
            TyKind::Adt(def_id) => self.coerce_int_to_enum(value, *def_id),
            _ => None,
        }
    }

    fn coerce_int_to_enum(&self, value: &Numeric, def_id: DefId) -> Option<Numeric> {
        let fields = self.enum_fields.get(&def_id)?;

        if let Numeric::Const(const_id) = value {
            if fields.iter().any(|(_, fid)| fid == const_id) {
                return None;
            }
            if let Some(const_value) = self.const_values.get(const_id)
                && self.is_valid_enum_const(const_value, fields)
            {
                return None;
            }
            return None;
        }

        let int_val = integer_value(value)?;
        for &(field_val, field_id) in fields {
            if field_val == int_val {
                return Some(Numeric::Const(field_id));
            }
        }
        None
    }

    fn is_valid_enum_const(&self, value: &Numeric, fields: &[(i128, DefId)]) -> bool {
        if let Numeric::Const(const_id) = value {
            if fields.iter().any(|(_, fid)| fid == const_id) {
                return true;
            }
            if let Some(const_value) = self.const_values.get(const_id) {
                return self.is_valid_enum_const(const_value, fields);
            }
        }
        false
    }

    fn is_exclusive(&self, value: &Numeric) -> bool {
        match value {
            Numeric::Const(const_id) => self
                .const_values
                .get(const_id)
                .is_some_and(|value| self.is_exclusive(value)),
            value => integer_value(value) == Some(1),
        }
    }

    fn process_annotations(&self, annotations: &mut [Ann], ty: &Ty) {
        for annotation in annotations {
            let Some(value_annotation) = annotation
                .def_id
                .and_then(|def_id| self.value_annotations.get(&def_id))
            else {
                continue;
            };

            let mut positional = value_annotation.params.iter();
            let mut exclusive = false;
            let sources: Vec<Option<BoundSource>> = annotation
                .args
                .iter()
                .map(|arg| {
                    let name = if arg.ident.name.is_empty() {
                        positional.next().map(String::as_str)
                    } else {
                        Some(arg.ident.name.as_str())
                    };
                    exclusive |= name == Some("bound") && self.is_exclusive(&arg.value);
                    value_annotation
                        .bound
                        .zip(name)
                        .and_then(|(kind, name)| kind.bound_source(name))
                })
                .collect();

            for (arg, source) in annotation.args.iter_mut().zip(sources) {
                if value_annotation.bound.is_some() && source.is_none() {
                    continue;
                }
                let bound = source.map(|source| (source, exclusive));
                if let Some(coerced) = self.coerce_numeric(&arg.value, ty, bound) {
                    arg.value = coerced;
                    arg.ty = Some(ty.clone());
                }
            }
        }
    }
}

impl Fold for DefaultAnnotation {
    fn fold_def(&mut self, mut def: Def) -> Def {
        if let DefKind::Alias(alias_ty) = &def.kind {
            let ty = alias_ty.ty.clone();
            self.process_annotations(&mut def.annotations, &ty);
        }
        ic_hir::fold::fold_def(self, def)
    }

    fn fold_member(&mut self, mut member: Member) -> Member {
        let ty = member.ty.clone();
        self.process_annotations(&mut member.annotations, &ty);
        ic_hir::fold::fold_member(self, member)
    }

    fn fold_variant(&mut self, mut variant: Variant) -> Variant {
        let ty = variant.ty.clone();
        self.process_annotations(&mut variant.annotations, &ty);
        ic_hir::fold::fold_variant(self, variant)
    }

    fn fold_union_ty(&mut self, mut union_ty: UnionTy) -> UnionTy {
        let ty = union_ty.disc.ty.clone();
        self.process_annotations(&mut union_ty.disc.annotations, &ty);
        ic_hir::fold::fold_union_ty(self, union_ty)
    }

    fn fold_annotation_ty(&mut self, mut annotation_ty: AnnotationTy) -> AnnotationTy {
        for param in &mut annotation_ty.params {
            let ty = param.ty.clone();
            self.process_annotations(&mut param.annotations, &ty);
        }
        ic_hir::fold::fold_annotation_ty(self, annotation_ty)
    }
}

#[must_use]
pub fn transform(mut hir: ResolvedGraph) -> ResolvedGraph {
    let _span = debug_span!("xform", name = "default_annotation").entered();
    debug!("applying transform");

    let mut folder = DefaultAnnotation::new(&hir.context);
    let def_ids: Vec<_> = hir.context.definitions.iter().map(|(id, _)| id).collect();

    for id in def_ids {
        hir.context.definitions.fold(id, |def| folder.fold_def(def));
    }

    hir
}
