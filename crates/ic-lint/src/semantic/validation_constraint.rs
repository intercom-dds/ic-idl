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
use ic_hir::hir::{Ann, AnnParam, Def, DefKind, Member, Ty, TyKind, Variant};
use ic_hir::visit::Visitor;
use ic_hir::{ResolvedGraph, visit};
use ic_hir_analysis::annotation::annotation_argument;
use ic_hir_analysis::constraint::{
    ConstraintKind, ConstraintTarget, Constraints, LengthLimit, PatternKind, constraint_chain,
    constraint_kind, declared_constraints, effective_constraints, length_value, pattern_kind,
};

use crate::{Category, Lint, LintCtx};

pub struct ValidationConstraint<'a> {
    ctx: &'a LintCtx<'a>,
    hir: &'a ResolvedGraph,
}

impl<'a> Lint<'a> for ValidationConstraint<'a> {
    fn name() -> &'static str {
        "validation-constraint"
    }

    fn category() -> Category {
        Category::Semantic
    }

    fn description() -> &'static str {
        "Validates targets, values, and typedef-chain repetition of @ext::min_length, \
         @ext::max_length, @ext::min_items, and @ext::pattern annotations"
    }

    fn check_hir(ctx: &'a LintCtx<'_>, hir: &ResolvedGraph) {
        let mut visitor = ValidationConstraint { ctx, hir };
        visit::walk_tree(&mut visitor, hir);
    }
}

impl<'a> ValidationConstraint<'a> {
    fn emit(&self, message: String, label: Label, help: Option<String>) {
        let mut diag = self
            .ctx
            .diag_span(Self::name(), Self::category(), message, label);
        if let Some(help) = help {
            diag = diag.help(help);
        }
        Self::report(self.ctx, diag);
    }

    fn check_targets(&self, target: &(impl ConstraintTarget + ?Sized), ty: &Ty) {
        let resolved = self.hir.context.resolve_ty(ty);
        for annotation in target.annotations() {
            let Some(kind) = constraint_kind(&self.hir.context, annotation) else {
                continue;
            };
            let (expected, matches) = match kind {
                ConstraintKind::MinLength | ConstraintKind::MaxLength | ConstraintKind::Pattern => {
                    ("string", matches!(resolved.kind, TyKind::String { .. }))
                }
                ConstraintKind::MinItems => {
                    ("sequence", matches!(resolved.kind, TyKind::Sequence { .. }))
                }
                _ => continue,
            };
            if !matches {
                self.emit(
                    format!("@{} applies only to {expected} types", kind.name()),
                    Label::new(annotation.ident.span)
                        .message(format!("target type is not a {expected}")),
                    None,
                );
            }
        }
    }

    fn check_values(&self, target: &(impl ConstraintTarget + ?Sized)) {
        let ctx = &self.hir.context;
        for annotation in target.annotations() {
            let Some(
                kind @ (ConstraintKind::MinLength
                | ConstraintKind::MaxLength
                | ConstraintKind::MinItems),
            ) = constraint_kind(ctx, annotation)
            else {
                continue;
            };
            let Some(argument) = annotation_argument(ctx, annotation, "value") else {
                continue;
            };
            if length_value(ctx, &argument.value).is_none() {
                self.emit(
                    format!("@{} value must be a non-negative integer", kind.name()),
                    Label::new(argument.ident.span).message("must be a non-negative integer"),
                    None,
                );
            }
        }
    }

    fn check_pattern_kinds(&self, target: &(impl ConstraintTarget + ?Sized), location: &str) {
        let ctx = &self.hir.context;
        let mut seen: Vec<(PatternKind, &Ann)> = Vec::new();
        for annotation in target.annotations() {
            if constraint_kind(ctx, annotation) != Some(ConstraintKind::Pattern) {
                continue;
            }
            let Some(kind) = pattern_kind(ctx, annotation) else {
                if let Some(argument) = annotation_argument(ctx, annotation, "kind") {
                    self.emit(
                        "@ext::pattern kind must be ECMA262, PYTHON, or XSD".to_string(),
                        Label::new(argument.ident.span).message("not a pattern kind"),
                        None,
                    );
                }
                continue;
            };
            let Some(&(_, first)) = seen.iter().find(|(seen_kind, _)| *seen_kind == kind) else {
                seen.push((kind, annotation));
                continue;
            };
            let name = Self::pattern_name(kind);
            let diag = self
                .ctx
                .diag_span(
                    Self::name(),
                    Self::category(),
                    format!("duplicate {name} on {location}"),
                    Label::new(annotation.ident.span).message("duplicate pattern kind"),
                )
                .label(Label::new(first.ident.span).message(format!("first {name} here")))
                .help(format!(
                    "{} {location} carries one @ext::pattern per kind",
                    if location.starts_with('a') { "an" } else { "a" }
                ));
            Self::report(self.ctx, diag);
        }
    }

    fn pattern_name(kind: PatternKind) -> String {
        format!("@ext::pattern(kind = {})", kind.name())
    }

    fn repeat_key(&self, annotation: &Ann) -> Option<(ConstraintKind, Option<PatternKind>)> {
        let ctx = &self.hir.context;
        let kind = constraint_kind(ctx, annotation)?;
        Some((kind, pattern_kind(ctx, annotation)))
    }

    fn check_type_bound(
        &self,
        limit: Option<LengthLimit<'_>>,
        constraint: ConstraintKind,
        ty: &Ty,
    ) {
        let Some(limit) = limit else {
            return;
        };
        let (annotation_name, kind, bound) =
            match (constraint, self.hir.context.resolve_ty(ty).kind) {
                (
                    ConstraintKind::MinLength,
                    TyKind::String {
                        bound: Some(bound), ..
                    },
                ) => ("min_length", "string", bound),
                (
                    ConstraintKind::MinItems,
                    TyKind::Sequence {
                        bound: Some(bound), ..
                    },
                ) => ("min_items", "sequence", bound),
                _ => return,
            };
        let bound = u64::try_from(bound).unwrap_or(u64::MAX);
        if limit.value > bound {
            self.emit(
                format!(
                    "@ext::{annotation_name} value ({}) exceeds the {kind} bound ({bound})",
                    limit.value
                ),
                Label::new(limit.annotation.ident.span)
                    .message(format!("no value of the {kind} type can satisfy this")),
                Some(format!(
                    "raise the {kind} bound or lower @ext::{annotation_name}"
                )),
            );
        }
    }

    fn check_length_order(&self, target: &'a (impl ConstraintTarget + ?Sized)) {
        let effective = effective_constraints(&self.hir.context, target);
        let (Some(min), Some(max)) = (effective.min_length, effective.max_length) else {
            return;
        };
        if (min.origin.is_some() && max.origin.is_some()) || min.value <= max.value {
            return;
        }

        let label = |length: &LengthLimit<'_>, name: &str| {
            let span = length.annotation.ident.span;
            match length.origin {
                Some(typedef) => Label::new(span)
                    .message(format!("@ext::{name} on typedef `{}`", typedef.ident.name)),
                None => Label::new(span).message(format!("@ext::{name} here")),
            }
        };
        let (primary, secondary) = if min.origin.is_none() {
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

    fn repeatable_constraints<'c>(constraints: &Constraints<'c>) -> Vec<&'c Ann> {
        [
            constraints.min_length.map(|limit| limit.annotation),
            constraints.max_length.map(|limit| limit.annotation),
            constraints.min_items.map(|limit| limit.annotation),
        ]
        .into_iter()
        .flatten()
        .chain(
            constraints
                .patterns
                .iter()
                .map(|pattern| pattern.annotation),
        )
        .collect()
    }

    fn check_repeated(&self, target: &'a (impl ConstraintTarget + ?Sized), location: &str) {
        let ctx = &self.hir.context;
        let mut chain = constraint_chain(ctx, target);
        let Some(declared) = chain.next() else {
            return;
        };
        let mut pending = Self::repeatable_constraints(&declared.constraints);

        for level in chain {
            let Some(typedef) = level.origin else {
                continue;
            };
            let inherited = Self::repeatable_constraints(&level.constraints);
            pending.retain(|local| {
                let key = self.repeat_key(local);
                let Some(previous) = inherited
                    .iter()
                    .find(|inherited| self.repeat_key(inherited) == key)
                else {
                    return true;
                };
                if let Some(key) = key {
                    self.report_repeated(key, local, previous, &typedef.ident.name, location);
                }
                false
            });
            if pending.is_empty() {
                break;
            }
        }
    }

    fn report_repeated(
        &self,
        (kind, pattern_kind): (ConstraintKind, Option<PatternKind>),
        local: &Ann,
        previous: &Ann,
        typedef_name: &str,
        location: &str,
    ) {
        let name = match pattern_kind {
            Some(pattern_kind) => Self::pattern_name(pattern_kind),
            None => format!("@{}", kind.name()),
        };
        let help = if location == "typedef" {
            format!("remove {name} from one of the typedefs")
        } else {
            format!("remove {name} from either the {location} or the typedef")
        };
        let diag = self
            .ctx
            .diag_span(
                Self::name(),
                Self::category(),
                format!("{name} is already defined on typedef `{typedef_name}`"),
                Label::new(local.ident.span).message(format!("{name} on {location}")),
            )
            .label(
                Label::new(previous.ident.span)
                    .message(format!("{name} already defined on `{typedef_name}`")),
            )
            .help(help);
        Self::report(self.ctx, diag);
    }

    fn check_annotations(&self, target: &'a (impl ConstraintTarget + ?Sized), location: &str) {
        let Some(ty) = target.ty() else {
            return;
        };
        self.check_targets(target, ty);
        self.check_values(target);
        self.check_pattern_kinds(target, location);
        self.check_repeated(target, location);

        let declared = declared_constraints(&self.hir.context, target);
        self.check_type_bound(declared.min_length, ConstraintKind::MinLength, ty);
        self.check_type_bound(declared.min_items, ConstraintKind::MinItems, ty);
        if declared.min_length.is_some() || declared.max_length.is_some() {
            self.check_length_order(target);
        }
    }
}

impl<'a> Visitor<'a> for ValidationConstraint<'a> {
    fn context(&self) -> &'a ic_hir::Context {
        &self.hir.context
    }

    fn visit_def(&mut self, def: &'a Def) {
        if matches!(def.kind, DefKind::Alias(_)) {
            self.check_annotations(def, "typedef");
        }
        visit::walk_def(self, def);
    }

    fn visit_member(&mut self, member: &'a Member) {
        self.check_annotations(member, "member");
        visit::walk_member(self, member);
    }

    fn visit_variant(&mut self, variant: &'a Variant) {
        self.check_annotations(variant, "variant");
        visit::walk_variant(self, variant);
    }

    fn visit_ann_param(&mut self, param: &'a AnnParam) {
        self.check_annotations(param, "annotation member");
        visit::walk_ann_param(self, param);
    }
}
