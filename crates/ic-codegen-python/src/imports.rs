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

use std::collections::{BTreeMap, BTreeSet, HashSet};

use ic_hir::hir::{DefFlags, DefId, DefKind, Member, Numeric, PrimitiveTy, Ty, TyKind};
use ic_hir::visit::Visitor;
use ic_hir::{Context, ResolvedGraph};
use ic_hir_analysis::annotation::{DefaultTarget, MemberLike, default_value};

use crate::codegen::PyGen;
use crate::py;
use crate::types::{collect_all_members, default_union_variants, wrapping_def};
use crate::writer::PyWriter;

#[derive(Debug, Clone)]
pub enum ImportStyle {
    /// `from .. import foo` -> `type_prefix.Type`
    Relative {
        module_name: String,
        type_prefix: String,
        depth: usize,
    },

    /// `from .. import foo as _alias` -> `type_prefix.Type`
    Aliased {
        module_name: String,
        alias: String,
        type_prefix: String,
        depth: usize,
    },

    /// `from ... import _types_file as _alias` -> `_alias.Type`
    Ancestor {
        types_file: String,
        alias: String,
        depth: usize,
    },
}

#[derive(Debug, Clone)]
pub struct FileImport {
    pub depth: usize,
    pub types_file: String,
    pub type_name: String,
    pub alias: Option<String>,
}

impl ImportStyle {
    pub fn subpackage_import(&self) -> Option<String> {
        match self {
            ImportStyle::Relative {
                module_name,
                depth: 0,
                ..
            } => Some(format!("from . import {module_name}")),
            ImportStyle::Aliased {
                module_name,
                alias,
                depth: 0,
                ..
            } => Some(format!("from . import {module_name} as {alias}")),
            _ => None,
        }
    }

    pub fn type_prefix(&self) -> String {
        match self {
            ImportStyle::Relative { type_prefix, .. }
            | ImportStyle::Aliased { type_prefix, .. } => type_prefix.clone(),
            ImportStyle::Ancestor { alias, .. } => alias.clone(),
        }
    }
}

#[derive(Default)]
pub struct ImportContext {
    pub module_imports: BTreeMap<DefId, ImportStyle>,
    pub file_imports: BTreeMap<DefId, FileImport>,
}

impl ImportContext {
    pub fn emit(&self, w: &mut PyWriter) {
        let mut relative_imports: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();

        for style in self
            .module_imports
            .values()
            .filter(|style| style.subpackage_import().is_none())
        {
            match style {
                ImportStyle::Relative {
                    module_name, depth, ..
                } => {
                    relative_imports
                        .entry(*depth)
                        .or_default()
                        .insert((module_name.as_str(), None));
                }
                ImportStyle::Aliased {
                    module_name,
                    alias,
                    depth,
                    ..
                } => {
                    relative_imports
                        .entry(*depth)
                        .or_default()
                        .insert((module_name.as_str(), Some(alias.as_str())));
                }
                ImportStyle::Ancestor {
                    types_file,
                    alias,
                    depth,
                } => {
                    relative_imports
                        .entry(*depth)
                        .or_default()
                        .insert((types_file.as_str(), Some(alias.as_str())));
                }
            }
        }

        for (depth, imports) in &relative_imports {
            let dots = ".".repeat(depth + 1);
            for &(module_name, alias) in imports {
                py!(w, "from ", dots, " import ", module_name);
                if let Some(alias) = alias
                    && alias != module_name
                {
                    py!(w, " as ", alias);
                }
                py!(w, "\n");
            }
        }

        let mut grouped_file_imports: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for import in self.file_imports.values() {
            grouped_file_imports
                .entry((import.depth, &import.types_file))
                .or_default()
                .push((&import.type_name, import.alias.as_deref()));
        }

        for ((depth, types_file), imports) in &grouped_file_imports {
            let dots = ".".repeat(depth + 1);
            py!(w, "from ", dots, *types_file, " import (\n");
            w.indent();
            for (type_name, alias) in imports {
                if let Some(alias) = alias {
                    py!(w, *type_name, " as ", *alias, ",\n");
                } else {
                    py!(w, *type_name, ",\n");
                }
            }
            w.dedent();
            py!(w, ")\n");
        }
    }
}

#[derive(Default)]
pub struct Stdlib {
    pub abc: bool,
    pub cache: bool,
    pub cts_type_info: bool,
    pub builtins: bool,
    pub copy: bool,
    pub dataclasses: bool,
    pub decimal: bool,
    pub enum_: bool,
    pub typing: bool,
}

#[derive(Default)]
pub struct Imports {
    pub stdlib: Stdlib,
    pub context: ImportContext,
}

impl Stdlib {
    pub fn emit(&self, w: &mut PyWriter) {
        py!(w, "from __future__ import annotations\n\n");

        if self.abc {
            py!(w, "import abc as _abc_\n");
        }
        if self.builtins {
            py!(w, "import builtins as _builtins_\n");
        }
        if self.copy {
            py!(w, "import copy as _copy_\n");
        }
        if self.dataclasses {
            py!(w, "import dataclasses as _dataclasses_\n");
        }
        if self.decimal {
            py!(w, "import decimal as _decimal_\n");
        }
        if self.enum_ {
            py!(w, "import enum as _enum_\n");
        }
        if self.cache {
            py!(w, "from functools import cache as _cache_\n");
        }
        if self.typing {
            py!(w, "import typing as _typing_\n");
        }

        if self.cts_type_info {
            py!(w, "\n");
            py!(w, "import intercom_cts.type_info as _type_info_\n");
        }

        if self.abc
            || self.builtins
            || self.cache
            || self.dataclasses
            || self.decimal
            || self.enum_
            || self.typing
        {
            py!(w, "\n");
        }
    }
}

pub fn parent_module(hir: &ResolvedGraph, def_id: DefId) -> Option<DefId> {
    let def = hir.context.type_of(def_id);
    let mut current = def.parent;

    while let Some(id) = current {
        let parent_def = hir.context.type_of(id);
        if matches!(parent_def.kind, DefKind::Module(_)) {
            return Some(id);
        }
        current = parent_def.parent;
    }

    None
}

pub fn path_root(hir: &ResolvedGraph, def_id: DefId) -> DefId {
    let mut root = def_id;
    let mut current = hir.context.type_of(def_id).parent;

    while let Some(id) = current {
        let def = hir.context.type_of(id);
        if matches!(def.kind, DefKind::Module(_)) {
            break;
        }
        root = id;
        current = def.parent;
    }

    root
}

pub fn is_exportable(hir: &ResolvedGraph, def_id: DefId) -> bool {
    let def = hir.context.type_of(def_id);
    if def.flags.contains(DefFlags::IS_BUILTIN) {
        return false;
    }

    match &def.kind {
        DefKind::Module(_) | DefKind::Bitset(_) | DefKind::Annotation(_) | DefKind::Decl(_) => {
            false
        }
        DefKind::Const(_) => !matches!(
            def.parent.map(|p| &hir.context.type_of(p).kind),
            Some(DefKind::Enum(_) | DefKind::Bitmask(_))
        ),
        _ => true,
    }
}

fn has_collision(
    hir: &ResolvedGraph,
    name: &str,
    current_module: &[String],
    local_defs: &[DefId],
) -> bool {
    for &def_id in local_defs {
        let def = hir.context.type_of(def_id);
        if def.ident.name == name {
            return true;
        }
    }

    current_module.last().is_some_and(|last| last == name)
}

struct ImportCollectorCtx<'a> {
    hir: &'a ResolvedGraph,
    current_module: &'a [String],
    local_defs: &'a [DefId],
    types_filename: &'a str,
}

fn resolve_deferred_aliases(
    hir: &ResolvedGraph,
    def_id: DefId,
    deferred: &BTreeSet<DefId>,
    dep_ids: &mut HashSet<DefId>,
) {
    let aliases: Vec<DefId> = dep_ids
        .iter()
        .filter(|id| deferred.contains(id))
        .copied()
        .collect();

    if aliases.is_empty() {
        return;
    }

    let ty_deps = hir.context.ty_deps(def_id);

    for alias_id in aliases {
        dep_ids.insert(hir.context.base_id_of(alias_id));

        if !ty_deps.contains(&alias_id) {
            dep_ids.remove(&alias_id);
        }
    }
}

fn resolve_numeric(
    hir: &ResolvedGraph,
    ty: Option<&Ty>,
    value: &Numeric,
    dep_ids: &mut HashSet<DefId>,
) {
    if let Some(parent_def) = wrapping_def(&hir.context, ty, value) {
        dep_ids.insert(parent_def.id);
    }

    match value {
        Numeric::Const(adt) => {
            dep_ids.insert(*adt);

            if let Some(parent_id) = hir.context.type_of(*adt).parent
                && matches!(
                    hir.context.type_of(parent_id).kind,
                    DefKind::Bitmask(_) | DefKind::Enum(_)
                )
            {
                dep_ids.insert(parent_id);
            }
        }
        Numeric::Array { values, ty, .. } | Numeric::Sequence { values, ty, .. } => {
            for value in values {
                resolve_numeric(hir, Some(ty), value, dep_ids);
            }
        }
        Numeric::Map {
            entries,
            key,
            value,
            ..
        } => {
            for (k, v) in entries {
                resolve_numeric(hir, Some(key), k, dep_ids);
                resolve_numeric(hir, Some(value), v, dep_ids);
            }
        }
        Numeric::Struct { ty, fields, .. } => {
            for (member, value) in collect_all_members(&hir.context, *ty)
                .into_iter()
                .zip(fields)
            {
                resolve_numeric(hir, Some(member.ty()), value, dep_ids);
            }

            dep_ids.insert(*ty);
        }
        Numeric::Union {
            ty,
            discriminant,
            value,
            field_index,
            ..
        } => {
            let DefKind::Union(union_ty) = &hir.context.definitions.get(*ty).kind else {
                return;
            };
            let Some(variant) = union_ty.variants.get(*field_index) else {
                return;
            };

            resolve_numeric(hir, Some(&union_ty.disc.ty), discriminant, dep_ids);
            resolve_numeric(hir, Some(&variant.ty), value, dep_ids);
            dep_ids.insert(*ty);
        }
        _ => {}
    }
}

fn resolve_default_ty(
    hir: &ResolvedGraph,
    ty: &Ty,
    member: &impl DefaultTarget,
    dep_ids: &mut HashSet<DefId>,
) {
    if let Some(value) = default_value(&hir.context, member) {
        resolve_numeric(hir, Some(ty), value, dep_ids);
    }
}

fn resolve_default_tys(hir: &ResolvedGraph, def_id: DefId, dep_ids: &mut HashSet<DefId>) {
    let def = hir.context.definitions.get(def_id);

    match &def.kind {
        DefKind::Const(const_ty) => {
            resolve_numeric(hir, Some(&const_ty.ty), &const_ty.value, dep_ids);
        }
        DefKind::Struct(struct_ty) => {
            for member in &struct_ty.members {
                resolve_default_ty(hir, &member.ty, member, dep_ids);
            }
        }
        DefKind::Except(except_ty) => {
            for member in &except_ty.members {
                resolve_default_ty(hir, &member.ty, member, dep_ids);
            }
        }
        DefKind::Valuetype(valuetype_ty) => {
            for attrib in &valuetype_ty.attributes {
                resolve_default_ty(hir, &attrib.ty, attrib, dep_ids);
            }
            for member in &valuetype_ty.members {
                resolve_default_ty(hir, &member.ty, member, dep_ids);
            }
        }
        DefKind::Union(union_ty) => {
            resolve_default_ty(hir, &union_ty.disc.ty, &union_ty.disc, dep_ids);

            let ((disc_init, variant_init), (default_case_disc, default_case_variant)) =
                default_union_variants(&hir.context, union_ty);

            resolve_numeric(hir, Some(&union_ty.disc.ty), &default_case_disc, dep_ids);
            resolve_numeric(hir, Some(&union_ty.disc.ty), &disc_init, dep_ids);
            resolve_default_ty(hir, &variant_init.ty, variant_init, dep_ids);
            resolve_default_ty(hir, &default_case_variant.ty, default_case_variant, dep_ids);
        }
        _ => {}
    }
}

fn collect_type_info_deps(hir: &ResolvedGraph, ty: &Ty, refs: &mut HashSet<DefId>) {
    match &ty.kind {
        TyKind::Adt(id) => {
            refs.insert(*id);
            let resolved = hir.context.resolve_ty(ty);
            if let TyKind::Adt(resolved_id) = resolved.kind {
                refs.insert(resolved_id);
            } else {
                collect_type_info_deps(hir, &resolved, refs);
            }
        }
        TyKind::Array { ty, .. } | TyKind::Sequence { ty, .. } => {
            collect_type_info_deps(hir, ty, refs);
        }
        TyKind::Map { key, elem, .. } => {
            collect_type_info_deps(hir, key, refs);
            collect_type_info_deps(hir, elem, refs);
        }
        _ => {}
    }
}

fn collect_type_info_deps_with_parents(
    hir: &ResolvedGraph,
    def_id: DefId,
    refs: &mut HashSet<DefId>,
) {
    let base_def = hir.context.base_def_of(def_id);
    for dep_id in hir.context.ty_deps(base_def.id) {
        collect_type_info_deps(hir, &hir.context.base_type_of(dep_id), refs);
    }

    let parent = match &hir.context.type_of(base_def.id).kind {
        DefKind::Struct(struct_ty) => struct_ty.parent,
        DefKind::Valuetype(value_ty) => value_ty.parent,
        _ => None,
    };

    if let Some(parent) = parent {
        collect_type_info_deps_with_parents(hir, parent.def_id, refs);
    }
}

fn collect_dep_ids(
    hir: &ResolvedGraph,
    def_id: DefId,
    deferred: &BTreeSet<DefId>,
    dep_ids: &mut HashSet<DefId>,
) {
    let mut def_deps = hir.context.deps(def_id);

    collect_type_info_deps_with_parents(hir, def_id, &mut def_deps);
    resolve_deferred_aliases(hir, def_id, deferred, &mut def_deps);
    resolve_default_tys(hir, def_id, &mut def_deps);

    dep_ids.extend(def_deps);

    let nested = match &hir.context.type_of(def_id).kind {
        DefKind::Interface(interface_ty) => &interface_ty.definitions,
        DefKind::Valuetype(valuetype_ty) => &valuetype_ty.definitions,
        _ => return,
    };

    for &nested_id in nested {
        collect_dep_ids(hir, nested_id, deferred, dep_ids);
    }
}

fn collect_module_imports(
    ctx: &ImportCollectorCtx,
    def_id: DefId,
    deferred: &BTreeSet<DefId>,
    module_path_fn: &impl Fn(DefId) -> Vec<String>,
    source_filename_fn: &impl Fn(DefId) -> Option<String>,
    context: &mut ImportContext,
) {
    let mut dep_ids = HashSet::new();
    collect_dep_ids(ctx.hir, def_id, deferred, &mut dep_ids);

    for dep_id in dep_ids {
        if !is_exportable(ctx.hir, dep_id) {
            continue;
        }

        if ctx.local_defs.contains(&dep_id) {
            continue;
        }

        let dep_module = module_path_fn(dep_id);
        if dep_module == ctx.current_module || dep_module.is_empty() {
            let root_id = path_root(ctx.hir, dep_id);
            if context.file_imports.contains_key(&root_id) || ctx.local_defs.contains(&root_id) {
                continue;
            }

            if let Some(dep_filename) = source_filename_fn(root_id) {
                let dep_types_file = format!("_{dep_filename}");
                let depth = ctx.current_module.len() - dep_module.len();

                if dep_types_file != ctx.types_filename || depth > 0 {
                    let root_def = ctx.hir.context.type_of(root_id);
                    let type_name = root_def.ident.name.clone();
                    let has_collision = ctx
                        .local_defs
                        .iter()
                        .any(|&id| ctx.hir.context.type_of(id).ident.name == type_name);

                    let alias = if has_collision {
                        Some(format!("_{type_name}"))
                    } else {
                        None
                    };

                    context.file_imports.insert(
                        root_id,
                        FileImport {
                            depth,
                            types_file: dep_types_file,
                            type_name,
                            alias,
                        },
                    );
                }
            }
            continue;
        }

        let dep_module_id = parent_module(ctx.hir, dep_id);

        if let Some(module_id) = dep_module_id
            && context.module_imports.contains_key(&module_id)
        {
            continue;
        }

        if let Some(module_id) = dep_module_id {
            let style = import_style(
                ctx.hir,
                ctx.current_module,
                &dep_module,
                ctx.local_defs,
                ctx.types_filename,
            );
            context.module_imports.insert(module_id, style);
        }
    }
}

fn is_ancestor(current_module: &[String], target_module: &[String]) -> bool {
    target_module.len() < current_module.len() && current_module.starts_with(target_module)
}

fn import_style(
    hir: &ResolvedGraph,
    current_module: &[String],
    target_module: &[String],
    local_defs: &[DefId],
    types_filename: &str,
) -> ImportStyle {
    // Handle root-level types (no module)
    if target_module.is_empty() {
        return ImportStyle::Relative {
            module_name: String::new(),
            type_prefix: String::new(),
            depth: current_module.len(),
        };
    }

    if is_ancestor(current_module, target_module) {
        let depth = current_module.len() - target_module.len();
        let alias = format!("_{}", target_module.join("_"));
        return ImportStyle::Ancestor {
            types_file: types_filename.to_string(),
            alias,
            depth,
        };
    }

    let common_len = current_module
        .iter()
        .zip(target_module.iter())
        .take_while(|(a, b)| a == b)
        .count();

    let remaining_path = &target_module[common_len..];
    let module_name = remaining_path[0].clone();
    let depth = current_module.len() - common_len;
    let type_prefix = remaining_path.join(".");

    if has_collision(hir, &module_name, current_module, local_defs) {
        let alias = format!("_{module_name}");
        let mut aliased_path = vec![alias.clone()];
        aliased_path.extend(remaining_path[1..].iter().cloned());
        let type_prefix = aliased_path.join(".");
        ImportStyle::Aliased {
            module_name,
            alias,
            type_prefix,
            depth,
        }
    } else {
        ImportStyle::Relative {
            module_name,
            type_prefix,
            depth,
        }
    }
}

pub fn collect_imports(
    hir: &ResolvedGraph,
    defs: &[DefId],
    current_module: &[String],
    types_filename: &str,
    deferred: &BTreeSet<DefId>,
    module_path_fn: impl Fn(DefId) -> Vec<String>,
    source_filename_fn: impl Fn(DefId) -> Option<String>,
) -> Imports {
    let mut imports = Imports::default();

    let ctx = ImportCollectorCtx {
        hir,
        current_module,
        local_defs: defs,
        types_filename,
    };

    for &def_id in defs {
        collect_stdlib_imports(hir, def_id, deferred, &mut imports);
        collect_module_imports(
            &ctx,
            def_id,
            deferred,
            &module_path_fn,
            &source_filename_fn,
            &mut imports.context,
        );
    }

    imports
}

struct StdlibVisitor<'a> {
    context: &'a Context,
    deferred: &'a BTreeSet<DefId>,
    stdlib: Stdlib,
}

impl StdlibVisitor<'_> {
    fn visit_type_info_ty(&mut self, ty: &Ty) {
        let resolved = self.context.resolve_ty(ty);

        if let TyKind::Adt(id) = ty.kind
            && self.deferred.contains(&id)
            && !matches!(resolved.kind, TyKind::Primitive(_))
        {
            self.visit_value_ty(&resolved);
        }

        match &resolved.kind {
            TyKind::Array { ty, .. } | TyKind::Sequence { ty, .. } => self.visit_type_info_ty(ty),
            TyKind::Map { key, elem, .. } => {
                self.visit_type_info_ty(key);
                self.visit_type_info_ty(elem);
            }
            _ => {}
        }
    }

    fn visit_value_ty(&mut self, ty: &Ty) {
        self.visit_stdlib_ty(ty);

        match &ty.kind {
            TyKind::Array { ty, .. } | TyKind::Sequence { ty, .. } => self.visit_value_ty(ty),
            TyKind::Map { key, elem, .. } => {
                self.visit_value_ty(key);
                self.visit_value_ty(elem);
            }
            _ => {}
        }
    }

    fn visit_stdlib_ty(&mut self, ty: &Ty) {
        match &ty.kind {
            TyKind::Primitive(PrimitiveTy::Float128) | TyKind::Fixed => {
                self.stdlib.decimal = true;
            }
            TyKind::Any => {
                self.stdlib.typing = true;
            }
            _ => {}
        }
    }

    fn visit_field_default<M>(&mut self, ty: &Ty, member: &M)
    where
        M: MemberLike + DefaultTarget,
    {
        let default_value = default_value(self.context, member);

        if default_value.is_some_and(PyGen::numeric_contains_const) {
            self.stdlib.copy = true;
        }

        if default_value.is_some_and(|v| self.default_needs_decimal(ty, v)) {
            self.stdlib.decimal = true;
        }
    }

    fn default_needs_decimal(&self, ty: &Ty, value: &Numeric) -> bool {
        match value {
            Numeric::Int8(_)
            | Numeric::UInt8(_)
            | Numeric::Int16(_)
            | Numeric::UInt16(_)
            | Numeric::Int32(_)
            | Numeric::UInt32(_)
            | Numeric::Int64(_)
            | Numeric::UInt64(_)
            | Numeric::Float(_)
            | Numeric::Double(_) => {
                matches!(
                    self.context.resolve_ty(ty).kind,
                    TyKind::Primitive(PrimitiveTy::Float128) | TyKind::Fixed
                )
            }
            Numeric::Array { ty, values } | Numeric::Sequence { ty, values } => {
                values.iter().any(|v| self.default_needs_decimal(ty, v))
            }
            Numeric::Map {
                key,
                value,
                entries,
            } => entries.iter().any(|(k, v)| {
                self.default_needs_decimal(key, k) || self.default_needs_decimal(value, v)
            }),
            Numeric::Struct { ty, fields } => collect_all_members(self.context, *ty)
                .iter()
                .zip(fields)
                .any(|(member, v)| self.default_needs_decimal(member.ty(), v)),
            Numeric::Union {
                ty,
                discriminant,
                field_index,
                value,
            } => {
                let DefKind::Union(union_ty) = &self.context.type_of(*ty).kind else {
                    return false;
                };
                self.default_needs_decimal(&union_ty.disc.ty, discriminant)
                    || union_ty
                        .variants
                        .get(*field_index)
                        .is_some_and(|v| self.default_needs_decimal(&v.ty, value))
            }
            _ => false,
        }
    }
}

impl<'a> ic_hir::visit::Visitor<'a> for StdlibVisitor<'a> {
    fn context(&self) -> &'a Context {
        self.context
    }

    fn visit_def(&mut self, def: &'a ic_hir::hir::Def) {
        match &def.kind {
            DefKind::Struct(_) | DefKind::Except(_) | DefKind::Valuetype(_) => {
                for member in collect_all_members(self.context, def.id) {
                    self.visit_type_info_ty(member.ty());
                }
            }
            DefKind::Union(union_ty) => {
                for variant in &union_ty.variants {
                    self.visit_type_info_ty(&variant.ty);
                }
            }
            _ => {}
        }

        match &def.kind {
            DefKind::Struct(_) | DefKind::Except(_) => {
                self.stdlib.builtins = true;
                self.stdlib.cache = true;
                self.stdlib.cts_type_info = true;
                self.stdlib.dataclasses = true;
            }
            DefKind::Union(union_ty) => {
                self.stdlib.builtins = true;
                self.stdlib.cache = true;
                self.stdlib.cts_type_info = true;
                self.stdlib.dataclasses = true;
                self.stdlib.typing = true;

                let ((_, default_variant_init), (_, default_case_variant)) =
                    default_union_variants(self.context, union_ty);

                self.visit_field_default(&default_case_variant.ty, default_case_variant);
                self.visit_field_default(&default_variant_init.ty, default_variant_init);
            }
            DefKind::Enum(_) | DefKind::Bitmask(_) => {
                self.stdlib.builtins = true;
                self.stdlib.cache = true;
                self.stdlib.cts_type_info = true;
                self.stdlib.enum_ = true;
            }
            DefKind::Alias(_) => {
                self.stdlib.typing = true;
            }
            DefKind::Const(_)
                if def.parent.is_none_or(|p| {
                    !matches!(
                        self.context.type_of(p).kind,
                        DefKind::Enum(_) | DefKind::Bitmask(_)
                    )
                }) =>
            {
                self.stdlib.typing = true;
            }
            DefKind::Interface(interface_ty) => {
                if interface_ty.parents.is_empty()
                    || !interface_ty.prototypes.is_empty()
                    || !interface_ty.attributes.is_empty()
                {
                    self.stdlib.abc = true;
                }
            }
            DefKind::Valuetype(value_ty) => {
                self.stdlib.builtins = true;
                self.stdlib.cache = true;
                self.stdlib.cts_type_info = true;
                self.stdlib.dataclasses = true;
                if !value_ty.prototypes.is_empty() || !value_ty.attributes.is_empty() {
                    self.stdlib.abc = true;
                }
            }
            _ => {}
        }

        ic_hir::visit::walk_def(self, def);
    }

    fn visit_ty(&mut self, ty: &'a Ty) {
        self.visit_stdlib_ty(&self.context.resolve_ty(ty));
        ic_hir::visit::walk_ty(self, ty);
    }

    fn visit_member(&mut self, member: &'a Member) {
        self.visit_field_default(&member.ty, member);
        ic_hir::visit::walk_member(self, member);
    }
}

fn collect_stdlib_imports(
    hir: &ResolvedGraph,
    def_id: DefId,
    deferred: &BTreeSet<DefId>,
    imports: &mut Imports,
) {
    let def = hir.context.definitions.get(def_id);
    let mut visitor = StdlibVisitor {
        context: &hir.context,
        deferred,
        stdlib: std::mem::take(&mut imports.stdlib),
    };
    visitor.visit_def(def);
    imports.stdlib = visitor.stdlib;
}
