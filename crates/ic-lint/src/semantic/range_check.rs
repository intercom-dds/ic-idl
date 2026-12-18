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

use std::cmp::Ordering;

use ic_diagnostic::Label;
use ic_hir::hir::{Def, DefKind, Numeric, Ty};
use ic_hir::visit::Visitor;
use ic_hir::{Context, ResolvedGraph, visit};
use ic_hir_analysis::annotation::{
    DefaultTarget, default_annotation, max_annotation, min_annotation, range_annotation, ranged,
};
use ic_hir_analysis::numeric::integer_value;
use ic_vfs::Span;

use crate::{Category, Lint, LintCtx};

#[derive(Clone, Copy)]
enum Number {
    Int(i128),
    Float(f64),
}

impl Number {
    fn new(ctx: &Context, value: &Numeric) -> Option<Self> {
        match value {
            Numeric::Float(v) => Some(Self::Float(f64::from(*v))),
            Numeric::Double(v) => Some(Self::Float(*v)),
            Numeric::Char(c) | Numeric::WChar(c) => Some(Self::Int(i128::from(u32::from(*c)))),
            Numeric::Const(id) => match &ctx.type_of(*id).kind {
                DefKind::Const(constant) => Self::new(ctx, &constant.value),
                _ => None,
            },
            _ => integer_value(value).map(Self::Int),
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "floating range comparison requires f64 values"
    )]
    fn compare(self, other: Self) -> Option<Ordering> {
        let float = |n| match n {
            Self::Int(v) => v as f64,
            Self::Float(v) => v,
        };
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => Some(a.cmp(&b)),
            _ => float(self).partial_cmp(&float(other)),
        }
    }
}

/// Checks that `@min`, `@max`, and `@range` annotations are respected by consts and @default annotations.
pub struct RangeCheck<'a> {
    ctx: &'a LintCtx<'a>,
    hir: &'a ic_hir::ResolvedGraph,
}

impl RangeCheck<'_> {
    fn range_check(&self, target: &impl DefaultTarget, value: &Numeric, ty: &Ty, span: Span) {
        let ctx = &self.hir.context;
        let Some(value) = Number::new(ctx, value) else {
            return;
        };
        let (min, max) = ranged(ctx, target);
        let violates = |bound: Option<&Numeric>, ordering| {
            bound
                .and_then(|bound| Number::new(ctx, bound))
                .is_some_and(|bound| value.compare(bound) == Some(ordering))
        };

        let source = if violates(min, Ordering::Less) {
            range_annotation(ctx, target).or_else(|| min_annotation(ctx, target))
        } else if violates(max, Ordering::Greater) {
            range_annotation(ctx, target).or_else(|| max_annotation(ctx, target))
        } else {
            return;
        };

        let mut diag = self.ctx.diag_span(
            Self::name(),
            Self::category(),
            format!("value violates range of type `{}`", ctx.type_name(ty)),
            Label::new(span).message("value violates type range"),
        );
        if let Some(source) = source {
            diag = diag.label(
                Label::new(source.ident.span)
                    .message(format!("`@{}` declared here", source.ident.name)),
            );
        }
        Self::report(self.ctx, diag);
    }

    fn check_annotations(&self, target: &impl DefaultTarget) {
        let Some(default) = default_annotation(&self.hir.context, target) else {
            return;
        };
        let Some(numeric) = default.args.first() else {
            return;
        };
        let Some(ty) = target.ty() else {
            return;
        };

        self.range_check(target, &numeric.value, ty, numeric.ident.span);
    }
}

impl<'a> Lint<'a> for RangeCheck<'a> {
    fn name() -> &'static str {
        "range-bound"
    }

    fn category() -> Category {
        Category::Semantic
    }

    fn description() -> &'static str {
        "Validates const and @default annotations respect ranged types"
    }

    fn check_hir(ctx: &'a LintCtx<'_>, hir: &ResolvedGraph) {
        let mut visitor = RangeCheck { ctx, hir };
        visit::walk_tree(&mut visitor, hir);
    }
}

impl<'a> Visitor<'a> for RangeCheck<'a> {
    fn context(&self) -> &'a ic_hir::Context {
        &self.hir.context
    }

    fn visit_alias(&mut self, def: &'a Def, _data: &'a ic_hir::hir::AliasTy) {
        self.check_annotations(def);
    }

    fn visit_const(&mut self, def: &'a Def, data: &'a ic_hir::hir::ConstTy) {
        self.range_check(def, &data.value, &data.ty, def.span);
    }

    fn visit_union(&mut self, _def: &'a Def, data: &'a ic_hir::hir::UnionTy) {
        self.check_annotations(&data.disc);
        for variant in &data.variants {
            self.check_annotations(variant);
        }
        visit::walk_union(self, data);
    }

    fn visit_member(&mut self, member: &'a ic_hir::hir::Member) {
        self.check_annotations(member);
    }
}
