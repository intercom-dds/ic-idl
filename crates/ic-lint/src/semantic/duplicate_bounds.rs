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

use ic_diagnostic::{Label, error_span};
use ic_hir::ResolvedGraph;
use ic_hir::hir::{Ann, AnnParam, Def, DefKind, Member, Ty, TyKind, UnionTy, Variant};
use ic_hir::visit::Visitor;
use ic_hir_analysis::annotation::{builtin_annotation, default_annotation};
use ic_hir_analysis::constraint::{
    ConstraintKind, ConstraintTarget, constraint_chain, constraint_kind,
};

use crate::{Category, Lint, LintCtx};

pub struct DuplicateBounds<'a> {
    ctx: &'a LintCtx<'a>,
    hir: &'a ResolvedGraph,
}

impl<'a> Lint<'a> for DuplicateBounds<'a> {
    fn name() -> &'static str {
        "duplicate-bounds"
    }

    fn category() -> Category {
        Category::Semantic
    }

    fn description() -> &'static str {
        "detects duplicate @min, @max, @range, @default, or @unit annotations across typedef chains"
    }

    fn check_hir(ctx: &'a LintCtx<'_>, hir: &ResolvedGraph) {
        let mut visitor = DuplicateBounds { ctx, hir };
        ic_hir::visit::walk_tree(&mut visitor, hir);
    }
}

#[derive(Default)]
struct BoundAnnotations<'a> {
    lower: Option<&'a Ann>,
    upper: Option<&'a Ann>,
    range: Option<&'a Ann>,
}

impl<'a> BoundAnnotations<'a> {
    fn has_any(&self) -> bool {
        self.lower.is_some() || self.upper.is_some() || self.range.is_some()
    }

    fn collect(ctx: &ic_hir::Context, annotations: &'a [Ann]) -> Self {
        let mut result = Self::default();

        for annotation in annotations {
            let slot = match constraint_kind(ctx, annotation) {
                Some(ConstraintKind::Lower) => &mut result.lower,
                Some(ConstraintKind::Upper) => &mut result.upper,
                Some(ConstraintKind::Range) => &mut result.range,
                _ => continue,
            };
            *slot = slot.or(Some(annotation));
        }

        result
    }
}

#[derive(Default)]
struct ValueAnnotations<'a> {
    default: Option<&'a Ann>,
    unit: Option<&'a Ann>,
}

impl<'a> ValueAnnotations<'a> {
    fn collect(ctx: &ic_hir::Context, annotations: &'a [Ann]) -> Self {
        Self {
            default: builtin_annotation(ctx, annotations, "default"),
            unit: builtin_annotation(ctx, annotations, "unit"),
        }
    }
}

impl DuplicateBounds<'_> {
    fn check_default_and_unit(&self, annotations: &[Ann], ty: &Ty, location: &str) {
        let local = ValueAnnotations::collect(&self.hir.context, annotations);
        self.check_inherited_values(&local, ty, location);
    }

    fn check_inherited_values(&self, local: &ValueAnnotations<'_>, ty: &Ty, location: &str) {
        if local.default.is_none() && local.unit.is_none() {
            return;
        }

        let mut ty = ty;
        while let TyKind::Adt(def_id) = ty.kind {
            let def = self.hir.context.type_of(def_id);
            let DefKind::Alias(alias) = &def.kind else {
                break;
            };
            let inherited = ValueAnnotations::collect(&self.hir.context, &def.annotations);

            for (name, local_ann, typedef_ann) in [
                ("@default", local.default, inherited.default),
                ("@unit", local.unit, inherited.unit),
            ] {
                if let (Some(local_ann), Some(typedef_ann)) = (local_ann, typedef_ann) {
                    self.report_duplicate(name, local_ann, typedef_ann, &def.ident.name, location);
                }
            }

            ty = &alias.ty;
        }
    }

    fn kind(&self, annotation: &Ann) -> Option<ConstraintKind> {
        constraint_kind(&self.hir.context, annotation)
    }

    fn check_bounds(&self, target: &(impl ConstraintTarget + ?Sized), location: &str) {
        let local = BoundAnnotations::collect(&self.hir.context, target.annotations());

        if let Some(range) = local.range
            && let Some(other) = local.lower.or(local.upper)
        {
            self.report_range_with_min_max(range, other);
            return;
        }

        if !local.has_any() {
            return;
        }

        self.check_typedef_chain(target, &local, location);
    }

    fn check_typedef_chain(
        &self,
        target: &(impl ConstraintTarget + ?Sized),
        local: &BoundAnnotations<'_>,
        location: &str,
    ) {
        let mut pending_range = local.range;
        let mut pending_lower = local.lower;
        let mut pending_upper = local.upper;

        for level in constraint_chain(&self.hir.context, target).skip(1) {
            if pending_range.is_none() && pending_lower.is_none() && pending_upper.is_none() {
                break;
            }
            let Some(def) = level.origin else {
                continue;
            };
            let typedef_bounds = BoundAnnotations::collect(&self.hir.context, level.annotations);
            let typedef_name = def.ident.name.as_str();

            if let Some(local_range) = pending_range {
                if let Some(typedef_ann) = typedef_bounds
                    .range
                    .or(typedef_bounds.lower)
                    .or(typedef_bounds.upper)
                {
                    self.report_edge_pair(local_range, typedef_ann, typedef_name, location);
                    pending_range = None;
                }
                continue;
            }

            let mut range_reported = false;
            for (pending, typedef_ann) in [
                (&mut pending_lower, typedef_bounds.lower),
                (&mut pending_upper, typedef_bounds.upper),
            ] {
                let Some(local_ann) = *pending else {
                    continue;
                };
                if let Some(typedef_ann) = typedef_ann {
                    self.report_edge_pair(local_ann, typedef_ann, typedef_name, location);
                    *pending = None;
                } else if let Some(typedef_range) = typedef_bounds.range {
                    if !range_reported {
                        self.report_edge_pair(local_ann, typedef_range, typedef_name, location);
                        range_reported = true;
                    }
                    *pending = None;
                }
            }
        }
    }

    fn report_edge_pair(&self, local: &Ann, typedef: &Ann, typedef_name: &str, location: &str) {
        if self.kind(local) == self.kind(typedef) {
            let name = format!("@{}", local.ident.name);
            self.report_duplicate(&name, local, typedef, typedef_name, location);
        } else {
            self.report_conflict_with_range(local, typedef, typedef_name, location);
        }
    }

    fn report_range_with_min_max(&self, range_ann: &Ann, other_ann: &Ann) {
        let other_name = format!("@{}", other_ann.ident.name);

        Self::report(
            self.ctx,
            error_span(
                format!("@range cannot be used together with {other_name}"),
                Label::new(range_ann.ident.span).message("@range annotation here"),
            )
            .label(
                Label::new(other_ann.ident.span).message(format!("{other_name} annotation here")),
            )
            .help("use either @range or @min/@max, not both"),
        );
    }

    fn report_duplicate(
        &self,
        name: &str,
        local: &Ann,
        typedef: &Ann,
        typedef_name: &str,
        location: &str,
    ) {
        let help = if location == "typedef" {
            format!("remove {name} from one of the typedefs")
        } else {
            format!("remove {name} from either the {location} or the typedef")
        };

        Self::report(
            self.ctx,
            error_span(
                format!("{name} is already defined on typedef `{typedef_name}`"),
                Label::new(local.ident.span).message(format!("{name} on {location}")),
            )
            .label(
                Label::new(typedef.ident.span)
                    .message(format!("{name} already defined on `{typedef_name}`")),
            )
            .help(help),
        );
    }

    fn report_conflict_with_range(
        &self,
        local: &Ann,
        typedef: &Ann,
        typedef_name: &str,
        location: &str,
    ) {
        let (first, second) = if self.kind(local) == Some(ConstraintKind::Range) {
            ("@range".to_string(), "@min or @max")
        } else {
            (format!("@{}", local.ident.name), "@range")
        };

        Self::report(
            self.ctx,
            error_span(
                format!("{first} conflicts with {second} on typedef `{typedef_name}`"),
                Label::new(local.ident.span).message(format!("{first} on {location}")),
            )
            .label(
                Label::new(typedef.ident.span)
                    .message(format!("conflicting annotation on `{typedef_name}`")),
            )
            .help("use either @range or @min/@max, not both"),
        );
    }
}

impl<'a> Visitor<'a> for DuplicateBounds<'a> {
    fn context(&self) -> &'a ic_hir::Context {
        &self.hir.context
    }

    fn visit_member(&mut self, member: &'a Member) {
        self.check_bounds(member, "member");
        self.check_default_and_unit(&member.annotations, &member.ty, "member");
    }

    fn visit_union(&mut self, _def: &'a Def, data: &'a UnionTy) {
        let local = ValueAnnotations {
            default: default_annotation(&self.hir.context, &data.disc),
            unit: None,
        };
        self.check_inherited_values(&local, &data.disc.ty, "discriminator");
        ic_hir::visit::walk_union(self, data);
    }

    fn visit_ann_param(&mut self, param: &'a AnnParam) {
        self.check_bounds(param, "annotation member");
        self.check_default_and_unit(&param.annotations, &param.ty, "annotation member");
    }

    fn visit_variant(&mut self, variant: &'a Variant) {
        self.check_bounds(variant, "variant");
        self.check_default_and_unit(&variant.annotations, &variant.ty, "variant");
    }

    fn visit_def(&mut self, def: &'a Def) {
        if let DefKind::Alias(alias) = &def.kind {
            self.check_bounds(def, "typedef");
            self.check_default_and_unit(&def.annotations, &alias.ty, "typedef");
        }
        ic_hir::visit::walk_def(self, def);
    }
}
