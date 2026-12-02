// Copyright 2024 KONGSBERG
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

use std::fmt;

use ic_diagnostic::Label;
use ic_hir::hir::{
    Ann, AnnArg, AnnParam, Def, DefFlags, DefKind, Member, Numeric, PrimitiveTy, Ty, TyKind,
    Variant,
};
use ic_hir::visit::Visitor;
use ic_hir::{ResolvedGraph, visit};
use ic_hir_analysis::numeric::coerce;

use crate::{Category, Lint, LintCtx};

/// Checks that `@min`, `@max`, `@range`, `@ext::exclusive_minimum` and `@ext::exclusive_maximum` annotations are valid
pub struct RangeBound<'a> {
    ctx: &'a LintCtx<'a>,
    hir: &'a ic_hir::ResolvedGraph,
}

#[derive(Clone, Copy)]
enum BoundValue {
    Integer(i128),
    Float(f64),
}

impl BoundValue {
    fn is_greater_than(self, other: Self) -> bool {
        match (self, other) {
            (Self::Integer(lhs), Self::Integer(rhs)) => lhs > rhs,
            (Self::Float(lhs), Self::Float(rhs)) => lhs > rhs,
            _ => false,
        }
    }
}

impl fmt::Display for BoundValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Integer(value) => value.fmt(formatter),
            Self::Float(value) => value.fmt(formatter),
        }
    }
}

#[derive(Clone, Copy)]
struct Bound<'a> {
    value: BoundValue,
    exclusive: bool,
    name: &'static str,
    annotation: &'a Ann,
    typedef: Option<&'a str>,
}

impl Bound<'_> {
    fn is_local(&self) -> bool {
        self.typedef.is_none()
    }

    fn is_range(&self) -> bool {
        self.name.starts_with("range")
    }
}

#[derive(Clone, Copy, Default)]
struct Interval<'a> {
    lower: Option<Bound<'a>>,
    upper: Option<Bound<'a>>,
}

impl Interval<'_> {
    fn is_complete(&self) -> bool {
        self.lower.is_some() && self.upper.is_some()
    }

    fn has_range(&self) -> bool {
        [self.lower, self.upper]
            .into_iter()
            .flatten()
            .any(|bound| bound.is_range())
    }
}

fn is_empty_interval(lower: &Bound<'_>, upper: &Bound<'_>) -> bool {
    match (lower.value, upper.value) {
        (BoundValue::Integer(low), BoundValue::Integer(high)) => {
            let low = if lower.exclusive {
                low.saturating_add(1)
            } else {
                low
            };
            let high = if upper.exclusive {
                high.saturating_sub(1)
            } else {
                high
            };
            low > high
        }
        (BoundValue::Float(low), BoundValue::Float(high)) => {
            low > high || ((lower.exclusive || upper.exclusive) && low >= high)
        }
        _ => false,
    }
}

impl<'a> Lint<'a> for RangeBound<'a> {
    fn name() -> &'static str {
        "range-bound"
    }

    fn category() -> Category {
        Category::Semantic
    }

    fn description() -> &'static str {
        "Validates @range, @min, @max, @ext::exclusive_minimum, and @ext::exclusive_maximum \
         annotation values"
    }

    fn check_hir(ctx: &'a LintCtx<'_>, hir: &ResolvedGraph) {
        let mut visitor = RangeBound { ctx, hir };
        visit::walk_tree(&mut visitor, hir);
    }
}

impl<'a> RangeBound<'a> {
    fn annotation_name(&self, annotation: &Ann) -> Option<&'a str> {
        let def = self.hir.context.base_def_of(annotation.def_id?);
        def.flags
            .contains(DefFlags::IS_BUILTIN)
            .then_some(def.ident.name.as_str())
    }

    fn annotation_argument<'b>(
        annotation: &'b Ann,
        name: &str,
        position: usize,
    ) -> Option<&'b AnnArg> {
        annotation
            .args
            .iter()
            .find(|argument| argument.ident.name == name)
            .or_else(|| {
                annotation
                    .args
                    .iter()
                    .filter(|argument| argument.ident.name.is_empty())
                    .nth(position)
            })
    }

    fn is_floating(&self, ty: &Ty) -> bool {
        matches!(
            self.hir.context.resolve_ty(ty).kind,
            TyKind::Primitive(PrimitiveTy::Float32 | PrimitiveTy::Float64 | PrimitiveTy::Float128)
        )
    }

    fn parse_value(&self, value: &Numeric, ty: &Ty) -> Option<BoundValue> {
        if self.is_floating(ty) {
            return self.numeric_float(value).map(BoundValue::Float);
        }
        let coerced = if let TyKind::Primitive(primitive) = self.hir.context.resolve_ty(ty).kind {
            coerce(value, primitive)
        } else {
            None
        };
        self.numeric_integer(coerced.as_ref().unwrap_or(value))
            .map(BoundValue::Integer)
    }

    fn annotation_value(
        &self,
        annotation: &Ann,
        argument: &str,
        position: usize,
        annotation_type: &str,
        ty: &Ty,
    ) -> Result<Option<BoundValue>, ()> {
        let Some(argument_value) = Self::annotation_argument(annotation, argument, position) else {
            return Ok(None);
        };
        if let Some(value) = self.parse_value(&argument_value.value, ty) {
            return Ok(Some(value));
        }

        let expected = if self.is_floating(ty) {
            "a number"
        } else {
            "an integer"
        };
        let message = if argument == "value" {
            format!("@{annotation_type} value must be {expected}")
        } else {
            format!("@{annotation_type} argument '{argument}' must be {expected}")
        };
        let diag = self.ctx.diag_span(
            Self::name(),
            Self::category(),
            message,
            Label::new(argument_value.ident.span).message(format!("must be {expected}")),
        );
        Self::report(self.ctx, diag);

        Err(())
    }

    fn numeric_integer(&self, value: &Numeric) -> Option<i128> {
        match value {
            Numeric::Char(value) | Numeric::WChar(value) => Some(i128::from(u32::from(*value))),
            Numeric::Int8(value) => Some(i128::from(*value)),
            Numeric::UInt8(value) => Some(i128::from(*value)),
            Numeric::Int16(value) => Some(i128::from(*value)),
            Numeric::UInt16(value) => Some(i128::from(*value)),
            Numeric::Int32(value) => Some(i128::from(*value)),
            Numeric::UInt32(value) => Some(i128::from(*value)),
            Numeric::Int64(value) => Some(i128::from(*value)),
            Numeric::UInt64(value) => Some(i128::from(*value)),
            Numeric::Const(def_id) => {
                let def = self.hir.context.type_of(*def_id);
                let DefKind::Const(constant) = &def.kind else {
                    return None;
                };

                self.numeric_integer(&constant.value)
            }
            _ => None,
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "floating range comparison requires f64 values"
    )]
    fn numeric_float(&self, value: &Numeric) -> Option<f64> {
        match value {
            Numeric::Char(value) | Numeric::WChar(value) => Some(f64::from(u32::from(*value))),
            Numeric::Int8(value) => Some(f64::from(*value)),
            Numeric::UInt8(value) => Some(f64::from(*value)),
            Numeric::Int16(value) => Some(f64::from(*value)),
            Numeric::UInt16(value) => Some(f64::from(*value)),
            Numeric::Int32(value) => Some(f64::from(*value)),
            Numeric::UInt32(value) => Some(f64::from(*value)),
            Numeric::Int64(value) => Some(*value as f64),
            Numeric::UInt64(value) => Some(*value as f64),
            Numeric::Float(value) => Some(f64::from(*value)),
            Numeric::Double(value) => Some(*value),
            Numeric::Const(def_id) => {
                let def = self.hir.context.type_of(*def_id);
                let DefKind::Const(constant) = &def.kind else {
                    return None;
                };

                self.numeric_float(&constant.value)
            }
            _ => None,
        }
    }

    /// Get the valid range for a type, resolving through aliases
    fn get_type_bounds(&self, ty: &Ty) -> Option<(i128, i128)> {
        match &self.hir.context.resolve_ty(ty).kind {
            TyKind::Primitive(prim) => match prim {
                PrimitiveTy::Int8 => Some((i128::from(i8::MIN), i128::from(i8::MAX))),
                PrimitiveTy::Int16 => Some((i128::from(i16::MIN), i128::from(i16::MAX))),
                PrimitiveTy::Int32 => Some((i128::from(i32::MIN), i128::from(i32::MAX))),
                PrimitiveTy::Int64 => Some((i128::from(i64::MIN), i128::from(i64::MAX))),
                PrimitiveTy::UInt8 => Some((0, i128::from(u8::MAX))),
                PrimitiveTy::UInt16 => Some((0, i128::from(u16::MAX))),
                PrimitiveTy::UInt32 => Some((0, i128::from(u32::MAX))),
                PrimitiveTy::UInt64 => Some((0, i128::from(u64::MAX))),
                PrimitiveTy::Char => Some((0, 127)),
                PrimitiveTy::WChar => Some((0, 65535)),
                _ => None,
            },
            _ => None,
        }
    }

    fn check_value_in_bounds(&self, value: i128, ty: &Ty, ann: &Ann, annotation_type: &str) {
        if let Some((min_bound, max_bound)) = self.get_type_bounds(ty) {
            if value < min_bound {
                let diag = self
                    .ctx
                    .diag_span(
                        Self::name(),
                        Self::category(),
                        format!(
                            "@{annotation_type} value {value} is less than type minimum \
                             {min_bound}"
                        ),
                        Label::new(ann.ident.span).message("value out of bounds"),
                    )
                    .help(format!("valid range is {min_bound}..{max_bound}"));
                Self::report(self.ctx, diag);
            } else if value > max_bound {
                let diag = self
                    .ctx
                    .diag_span(
                        Self::name(),
                        Self::category(),
                        format!(
                            "@{annotation_type} value {value} exceeds type maximum {max_bound}"
                        ),
                        Label::new(ann.ident.span).message("value out of bounds"),
                    )
                    .help(format!("valid range is {min_bound}..{max_bound}"));
                Self::report(self.ctx, diag);
            }
        }
    }

    fn check_range_annotation(&self, annotation: &Ann, ty: &Ty) {
        let Ok(min) = self.annotation_value(annotation, "min", 0, "range", ty) else {
            return;
        };
        let Ok(max) = self.annotation_value(annotation, "max", 1, "range", ty) else {
            return;
        };

        if let Some(BoundValue::Integer(min)) = min {
            self.check_value_in_bounds(min, ty, annotation, "range min");
        }
        if let Some(BoundValue::Integer(max)) = max {
            self.check_value_in_bounds(max, ty, annotation, "range max");
        }

        if let (Some(min), Some(max)) = (min, max)
            && min.is_greater_than(max)
        {
            let diag = self
                .ctx
                .diag_span(
                    Self::name(),
                    Self::category(),
                    format!("@range min value ({min}) is greater than max value ({max})"),
                    Label::new(annotation.ident.span).message("invalid range"),
                )
                .help("swap min and max values");
            Self::report(self.ctx, diag);
        } else if min.is_none() && max.is_none() {
            let diag = self
                .ctx
                .diag_span(
                    Self::name(),
                    Self::category(),
                    "@range annotation requires at least one of min or max",
                    Label::new(annotation.ident.span).message("empty range"),
                )
                .help("specify either min=value, max=value, or both");
            Self::report(self.ctx, diag);
        }
    }

    fn declared_interval(
        &self,
        annotations: &'a [Ann],
        ty: &Ty,
        typedef: Option<&'a str>,
        report: bool,
    ) -> Interval<'a> {
        let mut interval = Interval::default();
        let mut range = Interval::default();

        for annotation in annotations {
            let (label, exclusive, is_lower) = match self.annotation_name(annotation) {
                Some("min") => ("min", false, true),
                Some("exclusive_minimum") => ("ext::exclusive_minimum", true, true),
                Some("max") => ("max", false, false),
                Some("exclusive_maximum") => ("ext::exclusive_maximum", true, false),
                Some("range") => {
                    if report {
                        self.check_range_annotation(annotation, ty);
                    }
                    range = self.range_interval(annotation, ty);
                    continue;
                }
                _ => continue,
            };

            let value = if report {
                self.annotation_value(annotation, "value", 0, label, ty)
                    .ok()
                    .flatten()
            } else {
                Self::annotation_argument(annotation, "value", 0)
                    .and_then(|argument| self.parse_value(&argument.value, ty))
            };
            let Some(value) = value else {
                continue;
            };

            if report && let BoundValue::Integer(value) = value {
                self.check_value_in_bounds(value, ty, annotation, label);
            }

            let bound = Some(Bound {
                value,
                exclusive,
                name: label,
                annotation,
                typedef: None,
            });
            if is_lower {
                interval.lower = bound;
            } else {
                interval.upper = bound;
            }
        }

        if interval.lower.is_none() && interval.upper.is_none() {
            interval = range;
        }
        interval.with_typedef(typedef)
    }

    fn range_interval(&self, annotation: &'a Ann, ty: &Ty) -> Interval<'a> {
        let parse = |argument: &str, position: usize| {
            Self::annotation_argument(annotation, argument, position)
                .and_then(|argument| self.parse_value(&argument.value, ty))
        };
        let bound = |value: BoundValue, name: &'static str| Bound {
            value,
            exclusive: false,
            name,
            annotation,
            typedef: None,
        };

        Interval {
            lower: parse("min", 0).map(|value| bound(value, "range min")),
            upper: parse("max", 1).map(|value| bound(value, "range max")),
        }
    }

    fn inherit_from_typedefs(&self, interval: &mut Interval<'a>, ty: &Ty) {
        if interval.has_range() {
            return;
        }
        let mut current = ty;
        while !interval.is_complete() {
            let TyKind::Adt(def_id) = current.kind else {
                break;
            };
            let def = self.hir.context.type_of(def_id);
            let DefKind::Alias(alias) = &def.kind else {
                break;
            };

            let inherited =
                self.declared_interval(&def.annotations, ty, Some(def.ident.name.as_str()), false);
            if inherited.has_range() {
                break;
            }
            interval.lower = interval.lower.or(inherited.lower);
            interval.upper = interval.upper.or(inherited.upper);
            current = &alias.ty;
        }
    }

    fn check_type_endpoints(&self, interval: &Interval<'a>, ty: &Ty) {
        let Some((type_min, type_max)) = self.get_type_bounds(ty) else {
            return;
        };

        if let Some(lower) = interval.lower
            && lower.exclusive
            && let BoundValue::Integer(value) = lower.value
            && value == type_max
        {
            self.report_excludes_type(&lower, type_min, type_max, "greater");
        }
        if let Some(upper) = interval.upper
            && upper.exclusive
            && let BoundValue::Integer(value) = upper.value
            && value == type_min
        {
            self.report_excludes_type(&upper, type_min, type_max, "less");
        }
    }

    fn report_excludes_type(&self, bound: &Bound<'_>, type_min: i128, type_max: i128, side: &str) {
        let diag = self
            .ctx
            .diag_span(
                Self::name(),
                Self::category(),
                format!(
                    "@{} value {} leaves no valid values for the type",
                    bound.name, bound.value
                ),
                Label::new(bound.annotation.ident.span).message(format!(
                    "no value of the type is {side} than {}",
                    bound.value
                )),
            )
            .help(format!("valid range is {type_min}..{type_max}"));
        Self::report(self.ctx, diag);
    }

    fn check_order(&self, interval: &Interval<'a>) {
        let (Some(lower), Some(upper)) = (interval.lower, interval.upper) else {
            return;
        };
        if !lower.is_local() && !upper.is_local() {
            return;
        }
        if std::ptr::eq(lower.annotation, upper.annotation) {
            return;
        }
        if !is_empty_interval(&lower, &upper) {
            return;
        }

        let (message, help) = if lower.value.is_greater_than(upper.value) {
            (
                format!(
                    "@{} value ({}) is greater than @{} value ({})",
                    lower.name, lower.value, upper.name, upper.value
                ),
                format!(
                    "ensure @{} is less than or equal to @{}",
                    lower.name, upper.name
                ),
            )
        } else {
            (
                format!(
                    "@{} value ({}) and @{} value ({}) leave no valid values",
                    lower.name, lower.value, upper.name, upper.value
                ),
                "an exclusive bound excludes its own value; ensure at least one value lies \
                 between the bounds"
                    .to_string(),
            )
        };
        let label = |bound: &Bound<'_>, local_message: &str| match bound.typedef {
            Some(typedef) => Label::new(bound.annotation.ident.span)
                .message(format!("@{} on typedef `{typedef}`", bound.name)),
            None => Label::new(bound.annotation.ident.span).message(local_message.to_string()),
        };
        let (primary, secondary) = if lower.is_local() {
            (
                label(&lower, "min value here"),
                label(&upper, "max value here"),
            )
        } else {
            (
                label(&upper, "max value here"),
                label(&lower, "min value here"),
            )
        };

        let diag = self
            .ctx
            .diag_span(Self::name(), Self::category(), message, primary)
            .label(secondary)
            .help(help);
        Self::report(self.ctx, diag);
    }

    fn check_annotations(&self, annotations: &'a [Ann], ty: &'a Ty) {
        let mut interval = self.declared_interval(annotations, ty, None, true);
        self.check_type_endpoints(&interval, ty);
        self.inherit_from_typedefs(&mut interval, ty);
        self.check_order(&interval);
    }
}

impl<'a> Interval<'a> {
    fn with_typedef(self, typedef: Option<&'a str>) -> Self {
        let set = |bound: Bound<'a>| Bound { typedef, ..bound };
        Self {
            lower: self.lower.map(set),
            upper: self.upper.map(set),
        }
    }
}

impl<'a> Visitor<'a> for RangeBound<'a> {
    fn context(&self) -> &'a ic_hir::Context {
        &self.hir.context
    }

    fn visit_def(&mut self, def: &'a Def) {
        match &def.kind {
            DefKind::Const(const_ty) => {
                self.check_annotations(&def.annotations, &const_ty.ty);
            }
            DefKind::Alias(alias_ty) => {
                self.check_annotations(&def.annotations, &alias_ty.ty);
            }
            _ => {}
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
