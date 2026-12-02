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

use ic_diagnostic::Label;
use ic_hir::hir::{Ann, AnnParam, Def, DefFlags, DefKind, Member, Ty, TyKind, Variant};
use ic_hir::visit::Visitor;
use ic_hir::{ResolvedGraph, visit};
use ic_hir_analysis::numeric::integer_value;

use crate::{Category, Lint, LintCtx};

/// Checks targets and values of `@ext::min_length`, `@ext::max_length`, `@ext::min_items`,
/// and `@ext::pattern_*` annotations
pub struct ValidationConstraint<'a> {
    ctx: &'a LintCtx<'a>,
    hir: &'a ResolvedGraph,
}

#[derive(Clone, Copy)]
struct Length<'a> {
    value: i128,
    annotation: &'a Ann,
    typedef: Option<&'a str>,
}

#[derive(Clone, Copy, Default)]
struct LengthLimits<'a> {
    min: Option<Length<'a>>,
    max: Option<Length<'a>>,
}

impl<'a> Lint<'a> for ValidationConstraint<'a> {
    fn name() -> &'static str {
        "validation-constraint"
    }

    fn category() -> Category {
        Category::Semantic
    }

    fn description() -> &'static str {
        "Validates targets and values of @ext::min_length, @ext::max_length, @ext::min_items, \
         and @ext::pattern_* annotations"
    }

    fn check_hir(ctx: &'a LintCtx<'_>, hir: &ResolvedGraph) {
        let mut visitor = ValidationConstraint { ctx, hir };
        visit::walk_tree(&mut visitor, hir);
    }
}

impl<'a> ValidationConstraint<'a> {
    fn annotation_name(&self, annotation: &Ann) -> Option<&'a str> {
        let def = self.hir.context.base_def_of(annotation.def_id?);
        def.flags
            .contains(DefFlags::IS_BUILTIN)
            .then_some(def.ident.name.as_str())
    }

    fn length_limits(&self, annotations: &'a [Ann], typedef: Option<&'a str>) -> LengthLimits<'a> {
        let mut limits = LengthLimits::default();
        for annotation in annotations {
            let slot = match self.annotation_name(annotation) {
                Some("min_length") => &mut limits.min,
                Some("max_length") => &mut limits.max,
                _ => continue,
            };
            if let Some(value) = annotation
                .args
                .first()
                .and_then(|argument| integer_value(&argument.value))
            {
                *slot = Some(Length {
                    value,
                    annotation,
                    typedef,
                });
            }
        }
        limits
    }

    fn emit(&self, message: String, label: Label, help: Option<String>) {
        let mut diag = self
            .ctx
            .diag_span(Self::name(), Self::category(), message, label);
        if let Some(help) = help {
            diag = diag.help(help);
        }
        Self::report(self.ctx, diag);
    }

    fn check_targets(&self, annotations: &[Ann], ty: &Ty) {
        let resolved = self.hir.context.resolve_ty(ty);
        for annotation in annotations {
            let Some(name) = self.annotation_name(annotation) else {
                continue;
            };
            let (expected, matches) = match name {
                "min_length" | "max_length" | "pattern_ecma262" | "pattern_python"
                | "pattern_xsd" => ("string", matches!(resolved.kind, TyKind::String { .. })),
                "min_items" => ("sequence", matches!(resolved.kind, TyKind::Sequence { .. })),
                _ => continue,
            };
            if !matches {
                self.emit(
                    format!("@ext::{name} applies only to {expected} types"),
                    Label::new(annotation.ident.span)
                        .message(format!("target type is not a {expected}")),
                    None,
                );
            }
        }
    }

    fn check_type_bound(&self, annotations: &[Ann], ty: &Ty) {
        let (annotation_name, kind, bound) = match self.hir.context.resolve_ty(ty).kind {
            TyKind::String {
                bound: Some(bound), ..
            } => ("min_length", "string", bound),
            TyKind::Sequence {
                bound: Some(bound), ..
            } => ("min_items", "sequence", bound),
            _ => return,
        };
        let bound = i128::try_from(bound).unwrap_or(i128::MAX);

        for annotation in annotations {
            if self.annotation_name(annotation) != Some(annotation_name) {
                continue;
            }
            let Some(value) = annotation
                .args
                .first()
                .and_then(|argument| integer_value(&argument.value))
            else {
                continue;
            };
            if value > bound {
                self.emit(
                    format!(
                        "@ext::{annotation_name} value ({value}) exceeds the {kind} bound \
                         ({bound})"
                    ),
                    Label::new(annotation.ident.span)
                        .message(format!("no value of the {kind} type can satisfy this")),
                    Some(format!(
                        "raise the {kind} bound or lower @ext::{annotation_name}"
                    )),
                );
            }
        }
    }

    fn inherit_length_limits(&self, limits: &mut LengthLimits<'a>, ty: &Ty) {
        let mut current = ty;
        while limits.min.is_none() || limits.max.is_none() {
            let TyKind::Adt(def_id) = current.kind else {
                break;
            };
            let def = self.hir.context.type_of(def_id);
            let DefKind::Alias(alias) = &def.kind else {
                break;
            };
            let inherited = self.length_limits(&def.annotations, Some(def.ident.name.as_str()));
            limits.min = limits.min.or(inherited.min);
            limits.max = limits.max.or(inherited.max);
            current = &alias.ty;
        }
    }

    fn check_length_order(&self, limits: &LengthLimits<'a>) {
        let (Some(min), Some(max)) = (limits.min, limits.max) else {
            return;
        };
        if (min.typedef.is_some() && max.typedef.is_some()) || min.value <= max.value {
            return;
        }

        let label = |length: &Length<'_>, name: &str| {
            let span = length.annotation.ident.span;
            match length.typedef {
                Some(typedef) => {
                    Label::new(span).message(format!("@ext::{name} on typedef `{typedef}`"))
                }
                None => Label::new(span).message(format!("@ext::{name} here")),
            }
        };
        let (primary, secondary) = if min.typedef.is_none() {
            (label(&min, "min_length"), label(&max, "max_length"))
        } else {
            (label(&max, "max_length"), label(&min, "min_length"))
        };

        let diag = self
            .ctx
            .diag_span(
                Self::name(),
                Self::category(),
                format!(
                    "@ext::min_length value ({}) is greater than @ext::max_length value ({})",
                    min.value, max.value
                ),
                primary,
            )
            .label(secondary)
            .help("ensure @ext::min_length is less than or equal to @ext::max_length");
        Self::report(self.ctx, diag);
    }

    fn check_annotations(&self, annotations: &'a [Ann], ty: &'a Ty) {
        self.check_targets(annotations, ty);
        self.check_type_bound(annotations, ty);

        let mut limits = self.length_limits(annotations, None);
        if limits.min.is_none() && limits.max.is_none() {
            return;
        }
        self.inherit_length_limits(&mut limits, ty);
        self.check_length_order(&limits);
    }
}

impl<'a> Visitor<'a> for ValidationConstraint<'a> {
    fn context(&self) -> &'a ic_hir::Context {
        &self.hir.context
    }

    fn visit_def(&mut self, def: &'a Def) {
        if let DefKind::Alias(alias) = &def.kind {
            self.check_annotations(&def.annotations, &alias.ty);
        }
        visit::walk_def(self, def);
    }

    fn visit_member(&mut self, member: &'a Member) {
        self.check_annotations(&member.annotations, &member.ty);
        visit::walk_member(self, member);
    }

    fn visit_variant(&mut self, variant: &'a Variant) {
        self.check_annotations(&variant.annotations, &variant.ty);
        visit::walk_variant(self, variant);
    }

    fn visit_ann_param(&mut self, param: &'a AnnParam) {
        self.check_annotations(&param.annotations, &param.ty);
        visit::walk_ann_param(self, param);
    }
}
