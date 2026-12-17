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
use ic_hir_analysis::numeric::{coerce, integer_value};
use tracing::{debug, debug_span};

struct DefaultAnnotation {
    enum_fields: HashMap<DefId, Vec<(i128, DefId)>>,
    typedef_targets: HashMap<DefId, TyKind>,
    const_values: HashMap<DefId, Numeric>,
    struct_fields: HashMap<DefId, Vec<Ty>>,
    value_annotations: Vec<DefId>,
}

impl DefaultAnnotation {
    fn new(context: &Context) -> Self {
        let mut enum_fields = HashMap::new();
        let mut typedef_targets = HashMap::new();
        let mut const_values = HashMap::new();
        let mut struct_fields = HashMap::new();
        let mut value_annotations = Vec::new();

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
                DefKind::Struct(_) => {
                    struct_fields.insert(def_id, Self::collect_struct_fields(context, def_id));
                }
                DefKind::Annotation(_)
                    if def.flags.contains(DefFlags::IS_BUILTIN)
                        && matches!(
                            def.ident.name.as_str(),
                            "default" | "min" | "max" | "range"
                        ) =>
                {
                    value_annotations.push(def_id);
                }
                _ => {}
            }
        }

        Self {
            enum_fields,
            typedef_targets,
            const_values,
            struct_fields,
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

    fn collect_struct_fields(context: &Context, def_id: DefId) -> Vec<Ty> {
        let DefKind::Struct(struct_ty) = &context.base_def_of(def_id).kind else {
            return Vec::new();
        };

        let mut fields = struct_ty.parent.as_ref().map_or_else(Vec::new, |parent| {
            Self::collect_struct_fields(context, parent.def_id)
        });
        fields.extend(struct_ty.members.iter().map(|member| member.ty.clone()));
        fields
    }

    fn resolve_ty_kind<'a>(&'a self, ty: &'a TyKind) -> &'a TyKind {
        if let TyKind::Adt(def_id) = ty
            && let Some(resolved) = self.typedef_targets.get(def_id)
        {
            return self.resolve_ty_kind(resolved);
        }
        ty
    }

    fn coerce_numeric(&self, value: &Numeric, target_ty: &Ty) -> Option<Numeric> {
        match value {
            Numeric::Array { ty, values } => Some(Numeric::Array {
                ty: ty.clone(),
                values: values.iter().map(|v| self.coerce_element(v, ty)).collect(),
            }),
            Numeric::Sequence { ty, values } => Some(Numeric::Sequence {
                ty: ty.clone(),
                values: values.iter().map(|v| self.coerce_element(v, ty)).collect(),
            }),
            Numeric::Map {
                key,
                value,
                entries,
            } => Some(Numeric::Map {
                key: key.clone(),
                value: value.clone(),
                entries: entries
                    .iter()
                    .map(|(k, v)| (self.coerce_element(k, key), self.coerce_element(v, value)))
                    .collect(),
            }),
            Numeric::Struct { ty, fields } => {
                let field_types = self.struct_fields.get(ty)?;
                Some(Numeric::Struct {
                    ty: *ty,
                    fields: fields
                        .iter()
                        .zip(field_types)
                        .map(|(v, ty)| self.coerce_element(v, ty))
                        .collect(),
                })
            }
            _ => match self.resolve_ty_kind(&target_ty.kind) {
                TyKind::Primitive(primitive) => coerce(value, *primitive),
                TyKind::Adt(def_id) => self.coerce_int_to_enum(value, *def_id),
                _ => None,
            },
        }
    }

    fn coerce_element(&self, value: &Numeric, ty: &Ty) -> Numeric {
        self.coerce_numeric(value, ty)
            .unwrap_or_else(|| value.clone())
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

    fn process_annotations(&self, annotations: &mut [Ann], ty: &Ty) {
        for annotation in annotations {
            if !annotation
                .def_id
                .is_some_and(|def_id| self.value_annotations.contains(&def_id))
            {
                continue;
            }

            for arg in &mut annotation.args {
                if let Some(coerced) = self.coerce_numeric(&arg.value, ty) {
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
