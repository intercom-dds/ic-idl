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

//! Builtin validation constraints: numeric bounds, string lengths, sequence item counts, and
//! regular expression patterns.
//!
//! Values are returned exactly as stored in the HIR. Lints observe values as lowered; code
//! generators observe values after `ic_hir_xform::default_annotation` has coerced them to the
//! annotated type.

use ic_hir::Context;
use ic_hir::hir::{
    Ann, AnnParam, Def, DefFlags, DefId, DefKind, Member, Numeric, PrimitiveTy, Ty, TyKind, Variant,
};

use crate::annotation::{annotation_argument, builtin_annotation_def};
use crate::numeric::{coerce, integer_value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PatternKind {
    Ecma262,
    Python,
    Xsd,
}

impl PatternKind {
    /// The enumerator spelling in `@ext::pattern`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Ecma262 => "ECMA262",
            Self::Python => "PYTHON",
            Self::Xsd => "XSD",
        }
    }
}

/// The constraint a builtin annotation expresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstraintKind {
    Lower,
    Upper,
    Range,
    MinLength,
    MaxLength,
    MinItems,
    Pattern,
}

impl ConstraintKind {
    /// The canonical annotation spelling, without the leading `@`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Lower => "min",
            Self::Upper => "max",
            Self::Range => "range",
            Self::MinLength => "ext::min_length",
            Self::MaxLength => "ext::max_length",
            Self::MinItems => "ext::min_items",
            Self::Pattern => "ext::pattern",
        }
    }

    /// The bound supplied by the annotation parameter named `argument`.
    #[must_use]
    pub fn bound_source(self, argument: &str) -> Option<BoundSource> {
        Some(match (self, argument) {
            (Self::Lower, "value") => BoundSource::Min,
            (Self::Upper, "value") => BoundSource::Max,
            (Self::Range, "min") => BoundSource::RangeMin,
            (Self::Range, "max") => BoundSource::RangeMax,
            _ => return None,
        })
    }

    #[must_use]
    pub fn is_numeric_bound(self) -> bool {
        matches!(self, Self::Lower | Self::Upper | Self::Range)
    }
}

/// The annotation argument a numeric bound was taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundSource {
    Min,
    Max,
    RangeMin,
    RangeMax,
}

impl BoundSource {
    /// Coerces a bound value to `primitive`. A fractional value on an integer primitive is
    /// rounded to the bound that admits the same integers: inclusive lower and exclusive upper
    /// bounds round up, inclusive upper and exclusive lower bounds round down.
    #[must_use]
    pub fn coerce(
        self,
        value: &Numeric,
        primitive: PrimitiveTy,
        exclusive: bool,
    ) -> Option<Numeric> {
        let fractional = match (value, primitive) {
            (_, PrimitiveTy::Float32 | PrimitiveTy::Float64 | PrimitiveTy::Float128) => None,
            (Numeric::Float(value), _) => Some(f64::from(*value)),
            (Numeric::Double(value), _) => Some(*value),
            _ => None,
        };
        let Some(fractional) = fractional else {
            return coerce(value, primitive);
        };
        let is_lower = matches!(self, Self::Min | Self::RangeMin);
        let rounded = if is_lower == exclusive {
            fractional.floor()
        } else {
            fractional.ceil()
        };
        coerce(&Numeric::Double(rounded), primitive)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NumericBound<'a> {
    pub value: &'a Numeric,
    pub exclusive: bool,
    pub source: BoundSource,
    pub annotation: &'a Ann,
    /// `None` when declared on the target itself, otherwise the typedef it is inherited from.
    pub origin: Option<&'a Def>,
}

#[derive(Clone, Copy, Debug)]
pub struct LengthLimit<'a> {
    pub value: u64,
    pub annotation: &'a Ann,
    /// `None` when declared on the target itself, otherwise the typedef it is inherited from.
    pub origin: Option<&'a Def>,
}

#[derive(Clone, Copy, Debug)]
pub struct Pattern<'a> {
    pub kind: PatternKind,
    pub regex: &'a str,
    pub annotation: &'a Ann,
    /// `None` when declared on the target itself, otherwise the typedef it is inherited from.
    pub origin: Option<&'a Def>,
}

/// Validation constraints of one declaration or of a whole typedef chain.
///
/// When conflicting annotations are present, which the lints reject, the result is still
/// deterministic: within one declaration a dedicated bound annotation hides `@range`, and the
/// first annotation of each kind wins; across a typedef chain the nearest declaration wins.
#[derive(Clone, Debug, Default)]
pub struct Constraints<'a> {
    pub lower: Option<NumericBound<'a>>,
    pub upper: Option<NumericBound<'a>>,
    pub min_length: Option<LengthLimit<'a>>,
    pub max_length: Option<LengthLimit<'a>>,
    pub min_items: Option<LengthLimit<'a>>,
    /// At most one pattern per kind.
    pub patterns: Vec<Pattern<'a>>,
}

impl<'a> Constraints<'a> {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lower.is_none()
            && self.upper.is_none()
            && self.min_length.is_none()
            && self.max_length.is_none()
            && self.min_items.is_none()
            && self.patterns.is_empty()
    }

    #[must_use]
    pub fn pattern(&self, kind: PatternKind) -> Option<&Pattern<'a>> {
        self.patterns.iter().find(|pattern| pattern.kind == kind)
    }

    fn collect(ctx: &'a Context, annotations: &'a [Ann], origin: Option<&'a Def>) -> Self {
        let mut constraints = Self::default();
        let mut range = None;

        for annotation in annotations {
            let Some(kind) = constraint_kind(ctx, annotation) else {
                continue;
            };
            match kind {
                ConstraintKind::Lower if constraints.lower.is_none() => {
                    constraints.lower = is_exclusive_bound(ctx, annotation).and_then(|exclusive| {
                        numeric_bound(
                            ctx,
                            annotation,
                            "value",
                            exclusive,
                            BoundSource::Min,
                            origin,
                        )
                    });
                }
                ConstraintKind::Upper if constraints.upper.is_none() => {
                    constraints.upper = is_exclusive_bound(ctx, annotation).and_then(|exclusive| {
                        numeric_bound(
                            ctx,
                            annotation,
                            "value",
                            exclusive,
                            BoundSource::Max,
                            origin,
                        )
                    });
                }
                ConstraintKind::Range if range.is_none() => range = Some(annotation),
                ConstraintKind::MinLength if constraints.min_length.is_none() => {
                    constraints.min_length = length_limit(ctx, annotation, origin);
                }
                ConstraintKind::MaxLength if constraints.max_length.is_none() => {
                    constraints.max_length = length_limit(ctx, annotation, origin);
                }
                ConstraintKind::MinItems if constraints.min_items.is_none() => {
                    constraints.min_items = length_limit(ctx, annotation, origin);
                }
                ConstraintKind::Pattern => {
                    if let Some(pattern) = pattern(ctx, annotation, origin)
                        && constraints.pattern(pattern.kind).is_none()
                    {
                        constraints.patterns.push(pattern);
                    }
                }
                _ => {}
            }
        }

        if constraints.lower.is_none()
            && constraints.upper.is_none()
            && let Some(range) = range
        {
            constraints.lower =
                numeric_bound(ctx, range, "min", false, BoundSource::RangeMin, origin);
            constraints.upper =
                numeric_bound(ctx, range, "max", false, BoundSource::RangeMax, origin);
        }

        constraints
    }

    fn inherit(&mut self, inherited: Self) {
        self.lower = self.lower.or(inherited.lower);
        self.upper = self.upper.or(inherited.upper);
        self.min_length = self.min_length.or(inherited.min_length);
        self.max_length = self.max_length.or(inherited.max_length);
        self.min_items = self.min_items.or(inherited.min_items);
        for pattern in inherited.patterns {
            if self.pattern(pattern.kind).is_none() {
                self.patterns.push(pattern);
            }
        }
    }
}

fn numeric_bound<'a>(
    ctx: &Context,
    annotation: &'a Ann,
    argument: &str,
    exclusive: bool,
    source: BoundSource,
    origin: Option<&'a Def>,
) -> Option<NumericBound<'a>> {
    annotation_argument(ctx, annotation, argument).map(|argument| NumericBound {
        value: &argument.value,
        exclusive,
        source,
        annotation,
        origin,
    })
}

/// The value of a length or item count argument, read through constant references. `None` when
/// the value is not a non-negative integer.
#[must_use]
pub fn length_value(ctx: &Context, value: &Numeric) -> Option<u64> {
    u64::try_from(integer_value(resolve_constant(ctx, value)?)?).ok()
}

fn resolve_constant<'a>(ctx: &'a Context, value: &'a Numeric) -> Option<&'a Numeric> {
    let mut value = value;
    let mut visited = Vec::new();
    while let Numeric::Const(def_id) = value {
        if visited.contains(def_id) {
            return None;
        }
        visited.push(*def_id);
        let DefKind::Const(constant) = &ctx.type_of(*def_id).kind else {
            return None;
        };
        value = &constant.value;
    }
    Some(value)
}

fn enumerator_ordinal(ctx: &Context, annotation: &Ann, argument: &str) -> Option<i128> {
    let argument = annotation_argument(ctx, annotation, argument)?;
    integer_value(resolve_constant(ctx, &argument.value)?)
}

/// Whether a `@min` or `@max` annotation excludes its value. `None` when the `bound` argument is
/// not a `BoundKind` value.
#[must_use]
pub fn is_exclusive_bound(ctx: &Context, annotation: &Ann) -> Option<bool> {
    if annotation_argument(ctx, annotation, "bound").is_none() {
        return Some(false);
    }
    match enumerator_ordinal(ctx, annotation, "bound")? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// The kind of an `@ext::pattern` annotation. `None` when the `kind` argument is absent or not
/// a `PatternKind` value.
#[must_use]
pub fn pattern_kind(ctx: &Context, annotation: &Ann) -> Option<PatternKind> {
    match enumerator_ordinal(ctx, annotation, "kind")? {
        0 => Some(PatternKind::Ecma262),
        1 => Some(PatternKind::Python),
        2 => Some(PatternKind::Xsd),
        _ => None,
    }
}

fn length_limit<'a>(
    ctx: &Context,
    annotation: &'a Ann,
    origin: Option<&'a Def>,
) -> Option<LengthLimit<'a>> {
    let argument = annotation_argument(ctx, annotation, "value")?;
    let value = length_value(ctx, &argument.value)?;
    Some(LengthLimit {
        value,
        annotation,
        origin,
    })
}

fn pattern<'a>(
    ctx: &'a Context,
    annotation: &'a Ann,
    origin: Option<&'a Def>,
) -> Option<Pattern<'a>> {
    let kind = pattern_kind(ctx, annotation)?;
    let argument = annotation_argument(ctx, annotation, "value")?;
    let (Numeric::String(regex) | Numeric::WString(regex)) =
        resolve_constant(ctx, &argument.value)?
    else {
        return None;
    };
    Some(Pattern {
        kind,
        regex,
        annotation,
        origin,
    })
}

/// Classifies a builtin annotation definition. User-defined annotations yield `None`.
#[must_use]
pub fn constraint_kind_of_def(def: &Def) -> Option<ConstraintKind> {
    if !def.flags.contains(DefFlags::IS_BUILTIN) || !matches!(def.kind, DefKind::Annotation(_)) {
        return None;
    }
    Some(match def.ident.name.as_str() {
        "min" => ConstraintKind::Lower,
        "max" => ConstraintKind::Upper,
        "range" => ConstraintKind::Range,
        "min_length" => ConstraintKind::MinLength,
        "max_length" => ConstraintKind::MaxLength,
        "min_items" => ConstraintKind::MinItems,
        "pattern" => ConstraintKind::Pattern,
        _ => return None,
    })
}

#[must_use]
pub fn constraint_kind(ctx: &Context, annotation: &Ann) -> Option<ConstraintKind> {
    builtin_annotation_def(ctx, annotation).and_then(constraint_kind_of_def)
}

/// A declaration that can carry validation constraints.
pub trait ConstraintTarget {
    fn annotations(&self) -> &[Ann];

    /// The declared type, whose typedef chain contributes inherited constraints.
    fn ty(&self) -> Option<&Ty>;
}

impl ConstraintTarget for Member {
    fn annotations(&self) -> &[Ann] {
        &self.annotations
    }

    fn ty(&self) -> Option<&Ty> {
        Some(&self.ty)
    }
}

impl ConstraintTarget for Variant {
    fn annotations(&self) -> &[Ann] {
        &self.annotations
    }

    fn ty(&self) -> Option<&Ty> {
        Some(&self.ty)
    }
}

impl ConstraintTarget for AnnParam {
    fn annotations(&self) -> &[Ann] {
        &self.annotations
    }

    fn ty(&self) -> Option<&Ty> {
        Some(&self.ty)
    }
}

impl ConstraintTarget for Def {
    fn annotations(&self) -> &[Ann] {
        &self.annotations
    }

    fn ty(&self) -> Option<&Ty> {
        match &self.kind {
            DefKind::Alias(alias) => Some(&alias.ty),
            DefKind::Const(constant) => Some(&constant.ty),
            _ => None,
        }
    }
}

/// One declaration in a typedef chain.
#[derive(Clone, Debug)]
pub struct ConstraintLevel<'a> {
    /// `None` for the target itself, otherwise the typedef.
    pub origin: Option<&'a Def>,
    pub annotations: &'a [Ann],
    pub constraints: Constraints<'a>,
}

/// Iterator over a target and the typedefs its type is declared through, nearest first.
pub struct ConstraintChain<'a> {
    ctx: &'a Context,
    target: Option<&'a [Ann]>,
    next_ty: Option<&'a Ty>,
    visited: Vec<DefId>,
}

impl<'a> Iterator for ConstraintChain<'a> {
    type Item = ConstraintLevel<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(annotations) = self.target.take() {
            return Some(ConstraintLevel {
                origin: None,
                annotations,
                constraints: Constraints::collect(self.ctx, annotations, None),
            });
        }

        let TyKind::Adt(def_id) = self.next_ty?.kind else {
            self.next_ty = None;
            return None;
        };
        let def = self.ctx.type_of(def_id);
        let DefKind::Alias(alias) = &def.kind else {
            self.next_ty = None;
            return None;
        };
        if self.visited.contains(&def_id) {
            self.next_ty = None;
            return None;
        }
        self.visited.push(def_id);
        self.next_ty = Some(&alias.ty);

        Some(ConstraintLevel {
            origin: Some(def),
            annotations: &def.annotations,
            constraints: Constraints::collect(self.ctx, &def.annotations, Some(def)),
        })
    }
}

/// The target itself followed by each typedef its type is declared through.
#[must_use]
pub fn constraint_chain<'a>(
    ctx: &'a Context,
    target: &'a (impl ConstraintTarget + ?Sized),
) -> ConstraintChain<'a> {
    ConstraintChain {
        ctx,
        target: Some(target.annotations()),
        next_ty: target.ty(),
        visited: Vec::new(),
    }
}

/// Constraints declared on the target itself.
#[must_use]
pub fn declared_constraints<'a>(
    ctx: &'a Context,
    target: &'a (impl ConstraintTarget + ?Sized),
) -> Constraints<'a> {
    Constraints::collect(ctx, target.annotations(), None)
}

/// Constraints declared on the target merged with those inherited through its typedef chain.
#[must_use]
pub fn effective_constraints<'a>(
    ctx: &'a Context,
    target: &'a (impl ConstraintTarget + ?Sized),
) -> Constraints<'a> {
    let mut constraints = Constraints::default();
    for level in constraint_chain(ctx, target) {
        constraints.inherit(level.constraints);
    }
    constraints
}
