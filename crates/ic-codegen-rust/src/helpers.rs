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
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS “AS IS” AND
// ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
// WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
// FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
// DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
// CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
// OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
// OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::fmt::Write;

use ic_hir::ResolvedGraph;
use ic_hir::hir::{
    AliasTy, Def, DefFlags, DefId, DefKind, Member, Numeric, PrimitiveTy, Ty, TyKind,
};
use ic_hir_analysis::annotation::{
    Extensibility, MemberLike, extensibility, is_external, is_key, is_nested, is_newtype,
};
use ic_hir_analysis::member_id::{Autoid, effective_autoid};

use crate::codegen::RustGen;

impl RustGen<'_> {
    pub(crate) fn original_name(&self, def_id: DefId) -> &str {
        &self.original_hir.context.definitions.get(def_id).ident.name
    }

    pub(crate) fn original_qualified_name(&self, def_id: DefId) -> String {
        self.original_hir.context.qualified_name(def_id)
    }

    pub(crate) fn scoped_name(&self, target_def_id: DefId, relative_to_def_id: DefId) -> String {
        scoped_name(self.hir, target_def_id, relative_to_def_id)
    }

    pub(crate) fn struct_members(
        &self,
        struct_ty: &ic_hir::hir::StructTy,
    ) -> Vec<ic_hir::hir::Member> {
        let mut members = Vec::new();
        if let Some(parent) = struct_ty.parent {
            let parent_def = self.hir.context.definitions.get(parent.def_id);
            if let DefKind::Struct(parent_struct) = &parent_def.kind {
                members.extend(self.struct_members(parent_struct));
            }
        }
        members.extend(struct_ty.members.clone());
        members
    }

    pub(crate) fn original_struct_members(
        &self,
        struct_ty: &ic_hir::hir::StructTy,
    ) -> Vec<ic_hir::hir::Member> {
        let mut members = Vec::new();
        if let Some(parent) = struct_ty.parent {
            let parent_def = self.original_hir.context.definitions.get(parent.def_id);
            if let DefKind::Struct(parent_struct) = &parent_def.kind {
                members.extend(self.original_struct_members(parent_struct));
            }
        }
        members.extend(struct_ty.members.clone());
        members
    }

    pub fn member_type(&self, ty: &Ty, member: &impl MemberLike, ctx: DefId) -> String {
        let ty = self.rust_type(ty, ctx);
        if is_external(&self.hir.context, member) {
            format!("::std::boxed::Box<{ty}>")
        } else {
            ty
        }
    }

    pub(crate) fn valuetype_members(
        &self,
        value_ty: &ic_hir::hir::ValueTy,
    ) -> Vec<ic_hir::hir::Member> {
        let mut members = Vec::new();
        if let Some(parent) = value_ty.parent {
            let parent_def = self.hir.context.definitions.get(parent.def_id);
            if let DefKind::Valuetype(parent_value) = &parent_def.kind {
                members.extend(self.valuetype_members(parent_value));
            }
        }
        members.extend(value_ty.members.clone());
        members
    }

    pub(crate) fn original_valuetype_members(
        &self,
        value_ty: &ic_hir::hir::ValueTy,
    ) -> Vec<ic_hir::hir::Member> {
        let mut members = Vec::new();
        if let Some(parent) = value_ty.parent {
            let parent_def = self.original_hir.context.definitions.get(parent.def_id);
            if let DefKind::Valuetype(parent_value) = &parent_def.kind {
                members.extend(self.original_valuetype_members(parent_value));
            }
        }
        members.extend(value_ty.members.clone());
        members
    }

    pub(crate) fn is_copy_type(&self, ty: &Ty) -> bool {
        match &ty.kind {
            TyKind::Primitive(_) => true,
            TyKind::Array { ty: elem_ty, .. } => self.is_copy_type(elem_ty),
            TyKind::Adt(def_id) => {
                let def = self.hir.context.definitions.get(*def_id);
                matches!(def.kind, DefKind::Enum(_) | DefKind::Bitmask(_))
            }
            _ => false,
        }
    }

    pub(crate) fn is_string_const_literal(&self, ty: &Ty, value: &Numeric) -> bool {
        let resolved_ty = self.hir.context.resolve_ty(ty);
        if !matches!(resolved_ty.kind, TyKind::String { .. }) {
            return false;
        }
        match value {
            Numeric::String(_) | Numeric::WString(_) => true,
            Numeric::Const(def_id) => {
                let const_def = self.hir.context.definitions.get(*def_id);
                if let DefKind::Const(const_ty) = &const_def.kind {
                    self.is_string_const_literal(&const_ty.ty, &const_ty.value)
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    pub(crate) fn newtype_alias<'a>(&'a self, ty: &Ty) -> Option<(DefId, &'a AliasTy)> {
        let TyKind::Adt(mut def_id) = ty.kind else {
            return None;
        };

        loop {
            let def = self.hir.context.definitions.get(def_id);
            let DefKind::Alias(alias_ty) = &def.kind else {
                return None;
            };

            if is_newtype(&self.hir.context, def) {
                return Some((def_id, alias_ty));
            }

            let TyKind::Adt(next_id) = alias_ty.ty.kind else {
                return None;
            };
            def_id = next_id;
        }
    }
}

#[must_use]
pub fn scoped_name(hir: &ResolvedGraph, target_def_id: DefId, relative_to_def_id: DefId) -> String {
    let def = hir.context.definitions.get(target_def_id);
    let mut target_modules = vec![];
    let mut type_suffix = vec![];
    let mut current_id = def.parent;

    while let Some(id) = current_id {
        let parent_def = hir.context.definitions.get(id);
        match &parent_def.kind {
            DefKind::Module(_) => target_modules.push(parent_def.ident.name.as_str()),
            DefKind::Enum(_) | DefKind::Bitmask(_) => {
                type_suffix.push(parent_def.ident.name.as_str());
            }
            _ => {}
        }
        current_id = parent_def.parent;
    }

    target_modules.reverse();
    type_suffix.reverse();

    let ctx_modules = module_scope(hir, relative_to_def_id);
    relative_path(&target_modules, &ctx_modules, &type_suffix, &def.ident.name)
}

pub(crate) fn module_scope(hir: &ResolvedGraph, def_id: DefId) -> Vec<&str> {
    let mut scope = vec![];
    let mut current_id = hir.context.definitions.get(def_id).parent;

    while let Some(id) = current_id {
        let parent_def = hir.context.definitions.get(id);
        if matches!(parent_def.kind, DefKind::Module(_)) {
            scope.push(parent_def.ident.name.as_str());
        }
        current_id = parent_def.parent;
    }

    scope.reverse();
    scope
}

pub fn is_trivial(def: &Def) -> bool {
    def.flags.contains(DefFlags::IS_TRIVIAL)
}

pub fn is_copy(def: &Def) -> bool {
    is_trivial(def)
}

pub fn is_debug(def: &Def) -> bool {
    // Bitmasks do not derive debug. We provide a nicer implementation of
    // the `Debug` trait which emits the name of the constants instead of
    // just the underlying value.
    !matches!(def.kind, DefKind::Bitmask(_))
}

pub fn is_ord(def: &Def) -> bool {
    def.flags.contains(DefFlags::TOTAL_ORDER)
}

pub fn is_eq(def: &Def) -> bool {
    is_ord(def)
}

pub fn is_hash(def: &Def) -> bool {
    is_ord(def)
}

pub fn format_integer(val: i128) -> String {
    let s = val.to_string();
    let (sign, digits) = s
        .strip_prefix('-')
        .map_or(("", s.as_str()), |rest| ("-", rest));

    let mut result = String::new();
    for (i, ch) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            result.push('_');
        }
        result.push(ch);
    }

    format!("{}{}", sign, result.chars().rev().collect::<String>())
}

pub fn rust_primitive(ty: PrimitiveTy) -> &'static str {
    match ty {
        PrimitiveTy::Void => "()",
        PrimitiveTy::Bool => "bool",
        PrimitiveTy::Int8 => "i8",
        PrimitiveTy::Octet | PrimitiveTy::UInt8 => "u8",
        PrimitiveTy::Int16 => "i16",
        PrimitiveTy::UInt16 => "u16",
        PrimitiveTy::Int32 => "i32",
        PrimitiveTy::UInt32 => "u32",
        PrimitiveTy::Int64 => "i64",
        PrimitiveTy::UInt64 => "u64",
        PrimitiveTy::Float32 => "f32",
        PrimitiveTy::Float64 | PrimitiveTy::Float128 => "f64",
        PrimitiveTy::Char | PrimitiveTy::WChar => "char",
    }
}

fn all_members<'a>(ctx: &'a ic_hir::Context, def: &'a Def) -> impl Iterator<Item = &'a Member> {
    let mut members = Vec::new();
    let mut current = Some(def);
    while let Some(def) = current {
        let (parent, m) = match &def.kind {
            DefKind::Struct(s) => (s.parent, s.members.as_slice()),
            DefKind::Valuetype(v) => (v.parent, v.members.as_slice()),
            DefKind::Except(e) => (None, e.members.as_slice()),
            _ => (None, [].as_slice()),
        };
        members.push(m);
        current = parent.map(|p| ctx.base_def_of(p.def_id));
    }
    members.into_iter().rev().flatten()
}

fn has_key_member(ctx: &ic_hir::Context, def: &Def) -> bool {
    match &def.kind {
        DefKind::Union(u) => is_key(ctx, &u.disc),
        _ => all_members(ctx, def).any(|m| is_key(ctx, m)),
    }
}

pub fn type_flags(ctx: &ic_hir::Context, def: &Def, cts_prefix: &str) -> String {
    let mut flags = Vec::new();

    match extensibility(ctx, def) {
        Extensibility::Final => flags.push("IS_FINAL"),
        Extensibility::Appendable => flags.push("IS_APPENDABLE"),
        Extensibility::Mutable => flags.push("IS_MUTABLE"),
    }

    if is_nested(ctx, def) {
        flags.push("IS_NESTED");
    }

    if effective_autoid(ctx, def) == Autoid::Hash {
        flags.push("IS_AUTOID_HASH");
    }

    if has_key_member(ctx, def) {
        flags.push("IS_KEYED");
    }

    let mut result = format!("{cts_prefix}::TypeFlag::{}", flags[0]);
    for flag in &flags[1..] {
        _ = write!(result, ".union({cts_prefix}::TypeFlag::{flag})");
    }
    result
}

fn relative_path(
    target_modules: &[&str],
    ctx_modules: &[&str],
    type_suffix: &[&str],
    name: &str,
) -> String {
    let common = target_modules
        .iter()
        .zip(ctx_modules)
        .take_while(|(target, ctx)| target == ctx)
        .count();

    let ups = ctx_modules.len() - common;
    let downs = &target_modules[common..];
    let mut segments = vec![];

    if ups > 0 {
        segments.extend(std::iter::repeat_n("super", ups));
    } else if !downs.is_empty() {
        segments.push("self");
    }

    segments.extend_from_slice(downs);
    segments.extend_from_slice(type_suffix);
    segments.push(name);
    segments.join("::")
}

#[cfg(test)]
mod tests {
    use super::relative_path;

    #[test]
    fn same_module_is_bare() {
        assert_eq!(relative_path(&["a"], &["a"], &[], "Foo"), "Foo");
    }

    #[test]
    fn root_to_root_is_bare() {
        assert_eq!(relative_path(&[], &[], &[], "Foo"), "Foo");
    }

    #[test]
    fn parent_module_is_one_super() {
        assert_eq!(relative_path(&["a"], &["a", "b"], &[], "Foo"), "super::Foo");
    }

    #[test]
    fn root_from_nested_is_repeated_super() {
        assert_eq!(
            relative_path(&[], &["a", "b"], &[], "Foo"),
            "super::super::Foo"
        );
    }

    #[test]
    fn child_module_descends_from_self() {
        assert_eq!(
            relative_path(&["a", "b"], &["a"], &[], "Foo"),
            "self::b::Foo"
        );
    }

    #[test]
    fn nested_from_root_descends_from_self() {
        assert_eq!(
            relative_path(&["a", "b"], &[], &[], "Foo"),
            "self::a::b::Foo"
        );
    }

    #[test]
    fn cousin_module_ascends_then_descends() {
        assert_eq!(
            relative_path(&["x", "y"], &["a", "b", "c"], &[], "Foo"),
            "super::super::super::x::y::Foo"
        );
    }

    #[test]
    fn shared_prefix_is_not_re_descended() {
        assert_eq!(
            relative_path(&["a", "x"], &["a", "b", "c"], &[], "Foo"),
            "super::super::x::Foo"
        );
    }

    #[test]
    fn type_suffix_in_same_module_is_bare() {
        assert_eq!(
            relative_path(&["a"], &["a"], &["MyEnum"], "Red"),
            "MyEnum::Red"
        );
    }

    #[test]
    fn type_suffix_follows_module_path() {
        assert_eq!(
            relative_path(&["a"], &["b"], &["MyEnum"], "Red"),
            "super::a::MyEnum::Red"
        );
    }
}
