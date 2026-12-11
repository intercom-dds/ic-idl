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
use ic_hir::hir::{Ann, AnnParam, Def, DefKind, Member, Variant};
use ic_hir::visit::Visitor;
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
        "detects duplicate @min, @max, or @range annotations across typedef chains"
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

impl DuplicateBounds<'_> {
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
    }

    fn visit_ann_param(&mut self, param: &'a AnnParam) {
        self.check_bounds(param, "annotation member");
    }

    fn visit_variant(&mut self, variant: &'a Variant) {
        self.check_bounds(variant, "variant");
    }

    fn visit_def(&mut self, def: &'a Def) {
        if matches!(def.kind, DefKind::Alias(_)) {
            self.check_bounds(def, "typedef");
        }
        ic_hir::visit::walk_def(self, def);
    }
}
