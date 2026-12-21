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

//! Lint that checks @default annotation values are compatible with member types.

use ic_diagnostic::Label;
use ic_hir::ResolvedGraph;
use ic_hir::hir::{
    AliasTy, AnnParam, Def, DefId, DefKind, EnumTy, Member, Numeric, PrimitiveTy, StructTy, Ty,
    TyKind, UnionTy, Variant,
};
use ic_hir::visit::Visitor;
use ic_hir_analysis::annotation::{DefaultTarget, default_annotation, is_newtype};
use ic_hir_analysis::numeric::coerce;

use crate::{Category, Lint, LintCtx};

pub struct DefaultTypeMismatch<'a> {
    ctx: &'a LintCtx<'a>,
    hir: &'a ResolvedGraph,
}

impl<'a> Lint<'a> for DefaultTypeMismatch<'a> {
    fn name() -> &'static str {
        "default-type-mismatch"
    }

    fn category() -> Category {
        Category::Semantic
    }

    fn description() -> &'static str {
        "Detects when @default values are incompatible with member types"
    }

    fn check_hir(ctx: &'a LintCtx<'_>, hir: &ResolvedGraph) {
        let mut visitor = DefaultTypeMismatch { ctx, hir };
        ic_hir::visit::walk_tree(&mut visitor, hir);
    }
}

impl DefaultTypeMismatch<'_> {
    fn check_default(&self, target: &impl DefaultTarget, ty: &Ty) {
        let Some(default_ann) = default_annotation(&self.hir.context, target) else {
            return;
        };

        let Some(arg) = default_ann.args.first() else {
            return;
        };

        if !self.is_compatible(&arg.value, ty) {
            let diag = self.ctx.diag_span(
                Self::name(),
                Self::category(),
                format!(
                    "@default value is not compatible with member type `{}`",
                    self.ctx.slice(ty.span),
                ),
                Label::new(arg.ident.span).message("incompatible default value"),
            );
            Self::report(self.ctx, diag);
        } else if self.is_out_of_range(&arg.value, ty) {
            let diag = self.ctx.diag_span(
                Self::name(),
                Self::category(),
                format!(
                    "integer value out of range for '{}'",
                    self.ctx.slice(ty.span),
                ),
                Label::new(arg.ident.span).message("out of range"),
            );
            Self::report(self.ctx, diag);
        }
    }

    fn is_compatible(&self, value: &Numeric, ty: &Ty) -> bool {
        if let Numeric::Const(const_id) = value {
            return self.is_const_compatible(*const_id, ty);
        }

        let resolved_ty = self.hir.context.resolve_ty(ty);
        match (&resolved_ty.kind, value) {
            (_, Numeric::Null)
            | (TyKind::String { wide: false, .. }, Numeric::String(_))
            | (TyKind::String { wide: true, .. }, Numeric::WString(_)) => true,

            (TyKind::Primitive(prim), _) => Self::is_primitive_compatible(value, *prim),

            (
                TyKind::Sequence { ty: elem_ty, .. } | TyKind::Array { ty: elem_ty, .. },
                Numeric::Sequence { values, .. } | Numeric::Array { values, .. },
            ) => values.iter().all(|v| self.is_compatible(v, elem_ty)),

            (TyKind::Map { key, elem, .. }, Numeric::Map { entries, .. }) => entries
                .iter()
                .all(|(k, v)| self.is_compatible(k, key) && self.is_compatible(v, elem)),

            (TyKind::Map { key, elem, .. }, Numeric::Sequence { values, .. }) => {
                values.iter().all(|entry| {
                    if let Numeric::Sequence { values: pair, .. } = entry {
                        pair.len() >= 2
                            && self.is_compatible(&pair[0], key)
                            && self.is_compatible(&pair[1], elem)
                    } else {
                        false
                    }
                })
            }

            (TyKind::Adt(def_id), _) => {
                let def = self.hir.context.type_of(*def_id);
                match &def.kind {
                    DefKind::Struct(struct_ty) => {
                        let members = self.collect_struct_members(struct_ty);
                        self.is_struct_compatible(value, *def_id, &members)
                    }
                    DefKind::Enum(enum_ty) => self.is_valid_enum_value(value, enum_ty),
                    DefKind::Bitmask(bitmask_ty) => {
                        !matches!(value, Numeric::Float(_) | Numeric::Double(_))
                            && Self::is_primitive_compatible(value, bitmask_ty.ty)
                    }
                    _ => false,
                }
            }

            _ => false,
        }
    }

    fn collect_struct_members(&self, struct_ty: &StructTy) -> Vec<Member> {
        let mut parents = vec![];
        let mut parent = struct_ty.parent;
        while let Some(parent_ref) = parent {
            let parent_def = self.hir.context.type_of(parent_ref.def_id);
            if let DefKind::Struct(parent_struct) = &parent_def.kind {
                parents.push(parent_ref.def_id);
                parent = parent_struct.parent;
            } else {
                parent = None;
            }
        }

        let mut members = vec![];
        for parent_id in parents.into_iter().rev() {
            let parent_def = self.hir.context.type_of(parent_id);
            if let DefKind::Struct(parent_struct) = &parent_def.kind {
                members.extend(parent_struct.members.clone());
            }
        }
        members.extend(struct_ty.members.clone());
        members
    }

    fn is_struct_compatible(&self, value: &Numeric, def_id: DefId, members: &[Member]) -> bool {
        let fields = match value {
            Numeric::Struct { ty, fields } if *ty == def_id => fields,
            Numeric::Sequence { values, .. } | Numeric::Array { values, .. } => values,
            _ => return false,
        };

        fields.len() == members.len()
            && fields
                .iter()
                .zip(members)
                .all(|(field, member)| self.is_compatible(field, &member.ty))
    }

    fn is_const_compatible(&self, const_id: DefId, ty: &Ty) -> bool {
        let const_def = self.hir.context.type_of(const_id);
        let DefKind::Const(const_ty) = &const_def.kind else {
            return false;
        };
        self.types_compatible(&const_ty.ty, ty)
    }

    fn newtype_alias(&self, ty: &Ty) -> Option<DefId> {
        let TyKind::Adt(mut def_id) = ty.kind else {
            return None;
        };

        loop {
            let def = self.hir.context.definitions.get(def_id);
            let DefKind::Alias(alias_ty) = &def.kind else {
                return None;
            };

            if is_newtype(&self.hir.context, def) {
                return Some(def_id);
            }

            let TyKind::Adt(next_id) = alias_ty.ty.kind else {
                return None;
            };
            def_id = next_id;
        }
    }

    fn types_compatible(&self, a: &Ty, b: &Ty) -> bool {
        if self.newtype_alias(a) != self.newtype_alias(b) {
            return false;
        }

        let a = self.hir.context.resolve_ty(a);
        let b = self.hir.context.resolve_ty(b);

        match (&a.kind, &b.kind) {
            (
                TyKind::String {
                    wide: wide1,
                    bound: bound1,
                    ..
                },
                TyKind::String {
                    wide: wide2,
                    bound: bound2,
                    ..
                },
            ) => {
                wide1 == wide2
                    && bound2.is_none_or(|bound2| bound1.is_some_and(|bound1| bound1 <= bound2))
            }
            (TyKind::Primitive(pa), TyKind::Primitive(pb)) => pa == pb,
            (TyKind::Adt(id_a), TyKind::Adt(id_b)) => id_a == id_b,
            (
                TyKind::Array {
                    ty: ty1, len: len1, ..
                },
                TyKind::Array {
                    ty: ty2, len: len2, ..
                },
            ) => len1 == len2 && self.types_compatible(ty1, ty2),
            (
                TyKind::Sequence {
                    ty: ty1,
                    bound: bound1,
                    ..
                },
                TyKind::Sequence {
                    ty: ty2,
                    bound: bound2,
                    ..
                },
            ) => bound1 == bound2 && self.types_compatible(ty1, ty2),
            (
                TyKind::Map {
                    key: key1,
                    elem: elem1,
                    bound: bound1,
                    ..
                },
                TyKind::Map {
                    key: key2,
                    elem: elem2,
                    bound: bound2,
                    ..
                },
            ) => {
                bound1 == bound2
                    && self.types_compatible(key1, key2)
                    && self.types_compatible(elem1, elem2)
            }
            _ => false,
        }
    }

    fn is_valid_enum_value(&self, value: &Numeric, enum_ty: &EnumTy) -> bool {
        if let Numeric::Const(const_id) = value {
            if enum_ty.fields.contains(const_id) {
                return true;
            }

            let const_def = self.hir.context.type_of(*const_id);
            if let DefKind::Const(const_ty) = &const_def.kind
                && let Numeric::Const(_) = &const_ty.value
            {
                return self.is_valid_enum_value(&const_ty.value, enum_ty);
            }
            return false;
        }

        if let Some(int_val) = Self::numeric_to_i64(value) {
            enum_ty.fields.iter().any(|field_id| {
                let field_def = self.hir.context.type_of(*field_id);
                if let DefKind::Const(const_ty) = &field_def.kind {
                    Self::numeric_to_i64(&const_ty.value) == Some(int_val)
                } else {
                    false
                }
            })
        } else {
            false
        }
    }

    fn numeric_to_i64(value: &Numeric) -> Option<i64> {
        match value {
            Numeric::Char(value) | Numeric::WChar(value) => Some(i64::from(u32::from(*value))),
            Numeric::Int8(v) => Some(i64::from(*v)),
            Numeric::UInt8(v) => Some(i64::from(*v)),
            Numeric::Int16(v) => Some(i64::from(*v)),
            Numeric::UInt16(v) => Some(i64::from(*v)),
            Numeric::Int32(v) => Some(i64::from(*v)),
            Numeric::UInt32(v) => Some(i64::from(*v)),
            Numeric::Int64(v) => Some(*v),
            Numeric::UInt64(v) => i64::try_from(*v).ok(),
            _ => None,
        }
    }

    fn is_out_of_range(&self, value: &Numeric, ty: &Ty) -> bool {
        let Some(value) = Self::numeric_to_i128(value) else {
            return false;
        };

        let resolved_ty = self.hir.context.resolve_ty(ty);
        let prim = match &resolved_ty.kind {
            TyKind::Primitive(prim) => *prim,
            TyKind::Adt(def_id) => {
                let DefKind::Bitmask(bitmask_ty) = &self.hir.context.type_of(*def_id).kind else {
                    return false;
                };
                bitmask_ty.ty
            }
            _ => return false,
        };

        let (min, max) = match prim {
            PrimitiveTy::Int8 => (i128::from(i8::MIN), i128::from(i8::MAX)),
            PrimitiveTy::Octet | PrimitiveTy::UInt8 => (0, i128::from(u8::MAX)),
            PrimitiveTy::Int16 => (i128::from(i16::MIN), i128::from(i16::MAX)),
            PrimitiveTy::UInt16 => (0, i128::from(u16::MAX)),
            PrimitiveTy::Int32 => (i128::from(i32::MIN), i128::from(i32::MAX)),
            PrimitiveTy::UInt32 => (0, i128::from(u32::MAX)),
            PrimitiveTy::Int64 => (i128::from(i64::MIN), i128::from(i64::MAX)),
            PrimitiveTy::UInt64 => (0, i128::from(u64::MAX)),
            _ => return false,
        };

        !(min..=max).contains(&value)
    }

    fn numeric_to_i128(value: &Numeric) -> Option<i128> {
        match value {
            Numeric::Int8(v) => Some(i128::from(*v)),
            Numeric::UInt8(v) => Some(i128::from(*v)),
            Numeric::Int16(v) => Some(i128::from(*v)),
            Numeric::UInt16(v) => Some(i128::from(*v)),
            Numeric::Int32(v) => Some(i128::from(*v)),
            Numeric::UInt32(v) => Some(i128::from(*v)),
            Numeric::Int64(v) => Some(i128::from(*v)),
            Numeric::UInt64(v) => Some(i128::from(*v)),
            _ => None,
        }
    }

    fn is_primitive_compatible(value: &Numeric, prim: PrimitiveTy) -> bool {
        if matches!(value, Numeric::Float(_) | Numeric::Double(_))
            && matches!(
                prim,
                PrimitiveTy::Int8
                    | PrimitiveTy::Octet
                    | PrimitiveTy::UInt8
                    | PrimitiveTy::Int16
                    | PrimitiveTy::UInt16
                    | PrimitiveTy::Int32
                    | PrimitiveTy::UInt32
                    | PrimitiveTy::Int64
                    | PrimitiveTy::UInt64
            )
        {
            return coerce(value, prim).is_some();
        }

        matches!(
            (prim, value),
            (PrimitiveTy::Bool, Numeric::Bool(_))
                | (
                    PrimitiveTy::Char,
                    Numeric::Char(_)
                        | Numeric::Int8(_)
                        | Numeric::UInt8(_)
                        | Numeric::Int16(_)
                        | Numeric::UInt16(_)
                        | Numeric::Int32(_)
                        | Numeric::UInt32(_)
                )
                | (
                    PrimitiveTy::WChar,
                    Numeric::WChar(_)
                        | Numeric::Int8(_)
                        | Numeric::UInt8(_)
                        | Numeric::Int16(_)
                        | Numeric::UInt16(_)
                        | Numeric::Int32(_)
                        | Numeric::UInt32(_)
                )
                | (
                    PrimitiveTy::Int8
                        | PrimitiveTy::Octet
                        | PrimitiveTy::UInt8
                        | PrimitiveTy::Int16
                        | PrimitiveTy::UInt16
                        | PrimitiveTy::Int32
                        | PrimitiveTy::UInt32
                        | PrimitiveTy::Int64
                        | PrimitiveTy::UInt64,
                    Numeric::Int8(_)
                        | Numeric::UInt8(_)
                        | Numeric::Int16(_)
                        | Numeric::UInt16(_)
                        | Numeric::Int32(_)
                        | Numeric::UInt32(_)
                        | Numeric::Int64(_)
                        | Numeric::UInt64(_),
                )
                | (
                    PrimitiveTy::Float32 | PrimitiveTy::Float64 | PrimitiveTy::Float128,
                    Numeric::Int8(_)
                        | Numeric::UInt8(_)
                        | Numeric::Int16(_)
                        | Numeric::UInt16(_)
                        | Numeric::Int32(_)
                        | Numeric::UInt32(_)
                        | Numeric::Int64(_)
                        | Numeric::UInt64(_)
                        | Numeric::Float(_)
                        | Numeric::Double(_),
                )
        )
    }
}

impl<'a> Visitor<'a> for DefaultTypeMismatch<'a> {
    fn context(&self) -> &'a ic_hir::Context {
        &self.hir.context
    }

    fn visit_member(&mut self, member: &'a Member) {
        self.check_default(member, &member.ty);
        ic_hir::visit::walk_member(self, member);
    }

    fn visit_variant(&mut self, variant: &'a Variant) {
        self.check_default(variant, &variant.ty);
        ic_hir::visit::walk_variant(self, variant);
    }

    fn visit_ann_param(&mut self, param: &'a AnnParam) {
        self.check_default(param, &param.ty);
        ic_hir::visit::walk_ann_param(self, param);
    }

    fn visit_union(&mut self, _def: &'a Def, data: &'a UnionTy) {
        self.check_default(&data.disc, &data.disc.ty);
        ic_hir::visit::walk_union(self, data);
    }

    fn visit_alias(&mut self, def: &'a Def, data: &'a AliasTy) {
        self.check_default(def, &data.ty);
        ic_hir::visit::walk_alias(self, data);
    }
}
