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
use ic_hir::hir::{Ann, AnnParam, Def, DefKind, Member, Numeric, PrimitiveTy, Ty, TyKind, Variant};
use ic_hir::visit::Visitor;
use ic_hir::{ResolvedGraph, visit};
use ic_hir_analysis::annotation::annotation_argument;
use ic_hir_analysis::constraint::{
    BoundSource, ConstraintKind, ConstraintTarget, NumericBound, constraint_chain, constraint_kind,
    is_exclusive_bound,
};

use crate::{Category, Lint, LintCtx};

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
}

#[derive(Clone, Copy, Default)]
struct Interval<'a> {
    lower: Option<Bound<'a>>,
    upper: Option<Bound<'a>>,
}

fn is_range(bound: Option<&NumericBound<'_>>) -> bool {
    bound.is_some_and(|bound| matches!(bound.source, BoundSource::RangeMin | BoundSource::RangeMax))
}

fn bound_name(source: BoundSource) -> &'static str {
    match source {
        BoundSource::Min => "min",
        BoundSource::Max => "max",
        BoundSource::RangeMin => "range min",
        BoundSource::RangeMax => "range max",
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FloatPrecision {
    Single,
    Double,
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "single-precision targets compare values at f32 precision"
)]
fn is_empty_float_interval(
    low: f64,
    high: f64,
    lower_exclusive: bool,
    upper_exclusive: bool,
    precision: FloatPrecision,
) -> bool {
    match precision {
        FloatPrecision::Single => {
            let (low, high) = (low as f32, high as f32);
            let low = if lower_exclusive { low.next_up() } else { low };
            let high = if upper_exclusive {
                high.next_down()
            } else {
                high
            };
            low > high
        }
        FloatPrecision::Double => {
            let low = if lower_exclusive { low.next_up() } else { low };
            let high = if upper_exclusive {
                high.next_down()
            } else {
                high
            };
            low > high
        }
    }
}

fn is_empty_interval(lower: &Bound<'_>, upper: &Bound<'_>, precision: FloatPrecision) -> bool {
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
            is_empty_float_interval(low, high, lower.exclusive, upper.exclusive, precision)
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
        "Validates targets and values of @range, @min, and @max annotations"
    }

    fn check_hir(ctx: &'a LintCtx<'_>, hir: &ResolvedGraph) {
        let mut visitor = RangeBound { ctx, hir };
        visit::walk_tree(&mut visitor, hir);
    }
}

impl<'a> RangeBound<'a> {
    fn is_fractional(&self, ty: &Ty) -> bool {
        matches!(
            self.hir.context.resolve_ty(ty).kind,
            TyKind::Primitive(PrimitiveTy::Float32 | PrimitiveTy::Float64 | PrimitiveTy::Float128)
                | TyKind::Fixed
        )
    }

    fn parse_value(
        &self,
        value: &Numeric,
        ty: &Ty,
        source: BoundSource,
        exclusive: bool,
    ) -> Option<BoundValue> {
        if self.is_fractional(ty) {
            return self.numeric_float(value).map(BoundValue::Float);
        }
        let coerced = if let TyKind::Primitive(primitive) = self.hir.context.resolve_ty(ty).kind {
            source.coerce(value, primitive, exclusive)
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
        annotation_type: &str,
        ty: &Ty,
        exclusive: bool,
    ) -> Result<Option<BoundValue>, ()> {
        let Some(argument_value) = annotation_argument(&self.hir.context, annotation, argument)
        else {
            return Ok(None);
        };
        let Some(source) = constraint_kind(&self.hir.context, annotation)
            .and_then(|kind| kind.bound_source(argument))
        else {
            return Ok(None);
        };
        if let Some(value) = self.parse_value(&argument_value.value, ty, source, exclusive) {
            return Ok(Some(value));
        }

        let expected = if self.is_fractional(ty) {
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
                PrimitiveTy::Octet | PrimitiveTy::UInt8 => Some((0, i128::from(u8::MAX))),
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

    fn check_value_in_bounds(
        &self,
        value: i128,
        ty: &Ty,
        ann: &Ann,
        annotation_type: &str,
        exclusive: Option<ConstraintKind>,
    ) {
        if let Some((min_bound, max_bound)) = self.get_type_bounds(ty) {
            let (lowest, highest) = match exclusive {
                Some(ConstraintKind::Lower) => (min_bound - 1, max_bound),
                Some(ConstraintKind::Upper) => (min_bound, max_bound + 1),
                _ => (min_bound, max_bound),
            };
            let help = if (lowest, highest) == (min_bound, max_bound) {
                format!("valid range is {min_bound}..{max_bound}")
            } else {
                format!(
                    "valid range is {min_bound}..{max_bound}; an exclusive @{annotation_type} \
                     accepts {lowest}..{highest}"
                )
            };
            if value < lowest {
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
                    .help(help);
                Self::report(self.ctx, diag);
            } else if value > highest {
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
                    .help(help);
                Self::report(self.ctx, diag);
            }
        }
    }

    fn check_range_annotation(&self, annotation: &Ann, ty: &Ty) {
        let Ok(min) = self.annotation_value(annotation, "min", "range", ty, false) else {
            return;
        };
        let Ok(max) = self.annotation_value(annotation, "max", "range", ty, false) else {
            return;
        };

        if let Some(BoundValue::Integer(min)) = min {
            self.check_value_in_bounds(min, ty, annotation, "range min", None);
        }
        if let Some(BoundValue::Integer(max)) = max {
            self.check_value_in_bounds(max, ty, annotation, "range max", None);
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

    fn check_annotation_values(&self, annotations: &[Ann], ty: &Ty) {
        for annotation in annotations {
            let kind = match constraint_kind(&self.hir.context, annotation) {
                Some(ConstraintKind::Range) => {
                    self.check_range_annotation(annotation, ty);
                    continue;
                }
                Some(kind @ (ConstraintKind::Lower | ConstraintKind::Upper)) => kind,
                _ => continue,
            };
            let Some(exclusive) = is_exclusive_bound(&self.hir.context, annotation) else {
                self.report_invalid_bound_kind(annotation, kind);
                continue;
            };
            if let Ok(Some(BoundValue::Integer(value))) =
                self.annotation_value(annotation, "value", kind.name(), ty, exclusive)
            {
                let exclusive = exclusive.then_some(kind);
                self.check_value_in_bounds(value, ty, annotation, kind.name(), exclusive);
            }
        }
    }

    fn report_invalid_bound_kind(&self, annotation: &Ann, kind: ConstraintKind) {
        let span = annotation_argument(&self.hir.context, annotation, "bound")
            .map_or(annotation.ident.span, |argument| argument.ident.span);
        let diag = self.ctx.diag_span(
            Self::name(),
            Self::category(),
            format!("@{} bound must be INCLUSIVE or EXCLUSIVE", kind.name()),
            Label::new(span).message("not a bound kind"),
        );
        Self::report(self.ctx, diag);
    }

    fn bound(&self, bound: Option<&NumericBound<'a>>, ty: &Ty) -> Option<Bound<'a>> {
        let bound = bound?;
        Some(Bound {
            value: self.parse_value(bound.value, ty, bound.source, bound.exclusive)?,
            exclusive: bound.exclusive,
            name: bound_name(bound.source),
            annotation: bound.annotation,
            typedef: bound.origin.map(|origin| origin.ident.name.as_str()),
        })
    }

    fn interval(&self, target: &'a (impl ConstraintTarget + ?Sized), ty: &Ty) -> Interval<'a> {
        let mut chain = constraint_chain(&self.hir.context, target);
        let Some(declared) = chain.next() else {
            return Interval::default();
        };
        let local_has_range = is_range(declared.constraints.lower.as_ref())
            || is_range(declared.constraints.upper.as_ref());
        let mut interval = Interval {
            lower: self.bound(declared.constraints.lower.as_ref(), ty),
            upper: self.bound(declared.constraints.upper.as_ref(), ty),
        };
        self.check_type_endpoints(&interval, ty);
        if local_has_range {
            return interval;
        }

        for level in chain {
            if interval.lower.is_some() && interval.upper.is_some() {
                break;
            }
            let lower = level.constraints.lower.as_ref();
            let upper = level.constraints.upper.as_ref();
            if is_range(lower) || is_range(upper) {
                break;
            }
            interval.lower = interval.lower.or(self.bound(lower, ty));
            interval.upper = interval.upper.or(self.bound(upper, ty));
        }
        interval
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

    fn float_precision(&self, ty: &Ty) -> FloatPrecision {
        if matches!(
            self.hir.context.resolve_ty(ty).kind,
            TyKind::Primitive(PrimitiveTy::Float32)
        ) {
            FloatPrecision::Single
        } else {
            FloatPrecision::Double
        }
    }

    fn check_order(&self, interval: &Interval<'a>, ty: &Ty) -> bool {
        let (Some(lower), Some(upper)) = (interval.lower, interval.upper) else {
            return false;
        };
        if !lower.is_local() && !upper.is_local() {
            return false;
        }
        if std::ptr::eq(lower.annotation, upper.annotation) {
            return false;
        }
        if !is_empty_interval(&lower, &upper, self.float_precision(ty)) {
            return false;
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
        true
    }

    fn enumerator_values(&self, ty: &Ty) -> Option<(&'a str, Vec<i128>)> {
        let TyKind::Adt(def_id) = self.hir.context.resolve_ty(ty).kind else {
            return None;
        };
        let def = self.hir.context.type_of(def_id);
        let DefKind::Enum(enum_ty) = &def.kind else {
            return None;
        };
        let values = enum_ty
            .fields
            .iter()
            .filter_map(|&field_id| match &self.hir.context.type_of(field_id).kind {
                DefKind::Const(constant) => self.numeric_integer(&constant.value),
                _ => None,
            })
            .collect();
        Some((def.ident.name.as_str(), values))
    }

    fn check_enum_domain(&self, interval: &Interval<'a>, ty: &Ty) {
        let bounds: Vec<Bound<'a>> = [interval.lower, interval.upper]
            .into_iter()
            .flatten()
            .collect();
        if !bounds.iter().any(Bound::is_local) {
            return;
        }
        let Some((enum_name, values)) = self.enumerator_values(ty) else {
            return;
        };
        let satisfies = |interval: &Interval<'_>, value: i128| {
            let above = interval.lower.is_none_or(|lower| match lower.value {
                BoundValue::Integer(low) if lower.exclusive => value > low,
                BoundValue::Integer(low) => value >= low,
                BoundValue::Float(_) => true,
            });
            let below = interval.upper.is_none_or(|upper| match upper.value {
                BoundValue::Integer(high) if upper.exclusive => value < high,
                BoundValue::Integer(high) => value <= high,
                BoundValue::Float(_) => true,
            });
            above && below
        };
        let inherited = Interval {
            lower: interval.lower.filter(|bound| !bound.is_local()),
            upper: interval.upper.filter(|bound| !bound.is_local()),
        };
        if values.is_empty()
            || values.iter().any(|&value| satisfies(interval, value))
            || !values.iter().any(|&value| satisfies(&inherited, value))
        {
            return;
        }

        let label = |bound: &Bound<'_>| {
            let span = bound.annotation.ident.span;
            match bound.typedef {
                Some(typedef) => {
                    Label::new(span).message(format!("@{} on typedef `{typedef}`", bound.name))
                }
                None => Label::new(span).message(format!("@{} value {}", bound.name, bound.value)),
            }
        };
        let mut ordered = bounds.clone();
        ordered.sort_by_key(|bound| !bound.is_local());
        let mut diag = self.ctx.diag_span(
            Self::name(),
            Self::category(),
            format!("bounds leave no valid enumerator of `{enum_name}`"),
            label(&ordered[0]),
        );
        for bound in &ordered[1..] {
            diag = diag.label(label(bound));
        }
        let listed = values
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        diag = diag.help(format!("`{enum_name}` enumerator values are {listed}"));
        Self::report(self.ctx, diag);
    }

    fn is_numeric_target(&self, ty: &Ty) -> bool {
        match self.hir.context.resolve_ty(ty).kind {
            TyKind::Primitive(PrimitiveTy::Void | PrimitiveTy::Bool) => false,
            TyKind::Primitive(_) | TyKind::Fixed => true,
            TyKind::Adt(def_id) => {
                matches!(self.hir.context.type_of(def_id).kind, DefKind::Enum(_))
            }
            _ => false,
        }
    }

    fn check_target_type(&self, annotations: &[Ann], ty: &Ty) -> bool {
        if self.is_numeric_target(ty) {
            return true;
        }
        for annotation in annotations {
            if let Some(kind) = constraint_kind(&self.hir.context, annotation)
                && kind.is_numeric_bound()
            {
                let diag = self.ctx.diag_span(
                    Self::name(),
                    Self::category(),
                    format!(
                        "@{} applies only to numeric, character, and enum types",
                        kind.name()
                    ),
                    Label::new(annotation.ident.span).message("target type is not numeric"),
                );
                Self::report(self.ctx, diag);
            }
        }
        false
    }

    fn check_annotations(&self, target: &'a (impl ConstraintTarget + ?Sized)) {
        let Some(ty) = target.ty() else {
            return;
        };
        if !self.check_target_type(target.annotations(), ty) {
            return;
        }
        self.check_annotation_values(target.annotations(), ty);
        let interval = self.interval(target, ty);
        if !self.check_order(&interval, ty) {
            self.check_enum_domain(&interval, ty);
        }
    }
}

impl<'a> Visitor<'a> for RangeBound<'a> {
    fn context(&self) -> &'a ic_hir::Context {
        &self.hir.context
    }

    fn visit_def(&mut self, def: &'a Def) {
        if matches!(def.kind, DefKind::Const(_) | DefKind::Alias(_)) {
            self.check_annotations(def);
        }
        visit::walk_def(self, def);
    }

    fn visit_member(&mut self, member: &'a Member) {
        self.check_annotations(member);
        visit::walk_member(self, member);
    }

    fn visit_variant(&mut self, variant: &'a Variant) {
        self.check_annotations(variant);
        visit::walk_variant(self, variant);
    }

    fn visit_ann_param(&mut self, param: &'a AnnParam) {
        self.check_annotations(param);
        visit::walk_ann_param(self, param);
    }
}
