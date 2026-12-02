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

#[path = "../../ic-hir/tests/common/mod.rs"]
mod common;

use ic_hir::hir::{Def, DefKind, Member, Numeric};
use ic_hir_analysis::annotation::annotation_argument;
use ic_hir_analysis::constraint::{
    BoundSource, ConstraintKind, PatternDialect, constraint_chain, constraint_kind,
    declared_constraints, effective_constraints,
};

fn def<'a>(hir: &'a ic_hir::ResolvedGraph, name: &str) -> &'a Def {
    hir.context
        .definitions
        .iter()
        .find_map(|(_, def)| (def.ident.name == name).then_some(def))
        .unwrap()
}

fn members<'a>(hir: &'a ic_hir::ResolvedGraph, name: &str) -> &'a [Member] {
    match &def(hir, name).kind {
        DefKind::Struct(data) => &data.members,
        _ => panic!("Expected struct `{name}`"),
    }
}

#[test]
fn classifies_builtin_constraint_annotations() {
    let hir = common::parse_and_resolve_successfully(
        r#"
        struct S {
            @min(0) @max(1) @range(min = 0, max = 1)
            @ext::exclusive_minimum(0) @ext::exclusive_maximum(1) long a;
            @ext::min_length(1) @ext::max_length(2)
            @ext::pattern_ecma262("a") @ext::pattern_python("b") @ext::pattern_xsd("c") string b;
            @ext::min_items(1) sequence<long> c;
            @key long d;
        };
        "#,
    );
    let members = members(&hir, "S");
    let kinds = |member: &Member| {
        member
            .annotations
            .iter()
            .map(|annotation| constraint_kind(&hir.context, annotation))
            .collect::<Vec<_>>()
    };

    assert_eq!(
        kinds(&members[0]),
        [
            Some(ConstraintKind::Lower { exclusive: false }),
            Some(ConstraintKind::Upper { exclusive: false }),
            Some(ConstraintKind::Range),
            Some(ConstraintKind::Lower { exclusive: true }),
            Some(ConstraintKind::Upper { exclusive: true }),
        ]
    );
    assert_eq!(
        kinds(&members[1]),
        [
            Some(ConstraintKind::MinLength),
            Some(ConstraintKind::MaxLength),
            Some(ConstraintKind::Pattern(PatternDialect::Ecma262)),
            Some(ConstraintKind::Pattern(PatternDialect::Python)),
            Some(ConstraintKind::Pattern(PatternDialect::Xsd)),
        ]
    );
    assert_eq!(kinds(&members[2]), [Some(ConstraintKind::MinItems)]);
    assert_eq!(kinds(&members[3]), [None]);
    assert!(ConstraintKind::Range.is_numeric_bound());
    assert!(!ConstraintKind::MinItems.is_numeric_bound());
}

#[test]
fn resolves_declared_bounds() {
    let hir = common::parse_and_resolve_successfully(
        r"
        struct Properties {
            @MIN(-12) @MAX(12) short limits;
            @RANGE(max = 24, min = 12) short bounded;
            @ext::exclusive_minimum(0) @ext::exclusive_maximum(1.5) double open;
            long unbounded;
        };
        ",
    );
    let members = members(&hir, "Properties");

    let limits = declared_constraints(&hir.context, &members[0]);
    let lower = limits.lower.unwrap();
    let upper = limits.upper.unwrap();
    assert_eq!(lower.value, &Numeric::Int32(-12));
    assert_eq!((lower.exclusive, lower.source), (false, BoundSource::Min));
    assert_eq!(upper.value, &Numeric::Int32(12));
    assert_eq!((upper.exclusive, upper.source), (false, BoundSource::Max));
    assert!(lower.origin.is_none());

    let bounded = declared_constraints(&hir.context, &members[1]);
    assert_eq!(bounded.lower.unwrap().value, &Numeric::Int32(12));
    assert_eq!(bounded.lower.unwrap().source, BoundSource::RangeMin);
    assert_eq!(bounded.upper.unwrap().value, &Numeric::Int32(24));
    assert_eq!(bounded.upper.unwrap().source, BoundSource::RangeMax);

    let open = declared_constraints(&hir.context, &members[2]);
    let lower = open.lower.unwrap();
    let upper = open.upper.unwrap();
    assert_eq!(
        (lower.exclusive, lower.source),
        (true, BoundSource::ExclusiveMinimum)
    );
    assert_eq!(
        (upper.exclusive, upper.source),
        (true, BoundSource::ExclusiveMaximum)
    );
    assert_eq!(lower.value, &Numeric::Int32(0));

    assert!(declared_constraints(&hir.context, &members[3]).is_empty());
}

#[test]
fn resolves_positional_and_named_arguments() {
    let hir = common::parse_and_resolve_successfully(
        r"
        struct S {
            @min(5) @ext::exclusive_maximum(value = 9) long mixed;
            @range(max = 7, min = 3) long reversed;
        };
        ",
    );
    let members = members(&hir, "S");

    let positional = &members[0].annotations[0];
    assert_eq!(positional.args[0].ident.name, "");
    assert_eq!(
        annotation_argument(&hir.context, positional, "value").map(|argument| &argument.value),
        Some(&Numeric::Int32(5))
    );
    assert!(annotation_argument(&hir.context, positional, "min").is_none());

    let mixed = declared_constraints(&hir.context, &members[0]);
    assert_eq!(mixed.lower.unwrap().value, &Numeric::Int32(5));
    assert_eq!(mixed.upper.unwrap().value, &Numeric::Int32(9));

    let reversed = declared_constraints(&hir.context, &members[1]);
    assert_eq!(reversed.lower.unwrap().value, &Numeric::Int32(3));
    assert_eq!(reversed.upper.unwrap().value, &Numeric::Int32(7));
}

#[test]
fn preserves_constant_references() {
    let hir = common::parse_and_resolve_successfully(
        r"
        const short LOW = 1;
        const short HIGH = 12;
        struct Properties {
            @min(LOW) @ext::exclusive_maximum(HIGH) short value;
            @range(min = LOW, max = HIGH) short ranged;
        };
        ",
    );
    let members = members(&hir, "Properties");

    for member in members {
        let constraints = declared_constraints(&hir.context, member);
        let low = constraints.lower.unwrap().value;
        let high = constraints.upper.unwrap().value;
        assert!(matches!(low, Numeric::Const(_)));
        assert!(matches!(high, Numeric::Const(_)));
        assert_eq!(hir.context.unsigned_value(low), 1);
        assert_eq!(hir.context.unsigned_value(high), 12);
    }
}

#[test]
fn ignores_user_defined_annotations_with_builtin_names() {
    let hir = common::parse_and_resolve_successfully(
        r#"
        module Custom {
            @annotation min { any value; };
            @annotation range { any min; any max; };
            @annotation exclusive_minimum { any value; };
            @annotation min_length { unsigned long value; };
            @annotation pattern_xsd { string value; };
        };

        struct Properties {
            @Custom::min(1) @Custom::range(min = 1, max = 12) @Custom::exclusive_minimum(1)
            @Custom::min_length(1) @Custom::pattern_xsd("x") string custom;
        };
        "#,
    );
    let member = &members(&hir, "Properties")[0];

    assert!(
        member
            .annotations
            .iter()
            .all(|annotation| constraint_kind(&hir.context, annotation).is_none())
    );
    assert!(effective_constraints(&hir.context, member).is_empty());
}

#[test]
fn resolves_length_item_and_pattern_constraints() {
    let hir = common::parse_and_resolve_successfully(
        r#"
        struct S {
            @ext::min_length(3) @ext::max_length(24)
            @ext::pattern_ecma262("^[A-Z]+$") @ext::pattern_xsd("[A-Z]+") string name;
            @ext::min_items(2) sequence<long, 8> readings;
        };
        "#,
    );
    let members = members(&hir, "S");

    let name = declared_constraints(&hir.context, &members[0]);
    assert_eq!(name.min_length.unwrap().value, 3);
    assert_eq!(name.max_length.unwrap().value, 24);
    assert_eq!(
        name.pattern(PatternDialect::Ecma262).unwrap().regex,
        "^[A-Z]+$"
    );
    assert_eq!(name.pattern(PatternDialect::Xsd).unwrap().regex, "[A-Z]+");
    assert!(name.pattern(PatternDialect::Python).is_none());
    assert!(name.lower.is_none());

    let readings = declared_constraints(&hir.context, &members[1]);
    assert_eq!(readings.min_items.unwrap().value, 2);
}

#[test]
fn conflicting_annotations_resolve_deterministically() {
    let hir = common::parse_and_resolve_successfully(
        r#"
        struct S {
            @ext::exclusive_minimum(1) @min(2) long first_wins;
            @range(min = 0, max = 10) @max(5) long dedicated_hides_range;
            @ext::pattern_python("a") @ext::pattern_python("b") string first_pattern;
        };
        "#,
    );
    let members = members(&hir, "S");

    let first_wins = declared_constraints(&hir.context, &members[0]);
    assert_eq!(
        first_wins.lower.unwrap().source,
        BoundSource::ExclusiveMinimum
    );

    let dedicated = declared_constraints(&hir.context, &members[1]);
    assert!(dedicated.lower.is_none());
    assert_eq!(dedicated.upper.unwrap().source, BoundSource::Max);

    let patterns = declared_constraints(&hir.context, &members[2]);
    assert_eq!(patterns.patterns.len(), 1);
    assert_eq!(patterns.patterns[0].regex, "a");
}

#[test]
fn walks_typedef_chain_nearest_first() {
    let hir = common::parse_and_resolve_successfully(
        r#"
        @min(0) @ext::max_length(9) typedef string Base;
        @ext::pattern_xsd("[a-z]+") typedef Base Middle;
        typedef Middle Outer;

        struct S {
            @ext::min_length(1) Outer value;
            Base direct;
        };
        "#,
    );
    let members = members(&hir, "S");

    let origins = constraint_chain(&hir.context, &members[0])
        .map(|level| level.origin.map(|origin| origin.ident.name.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(origins, [None, Some("Outer"), Some("Middle"), Some("Base")]);

    let declared = declared_constraints(&hir.context, &members[0]);
    assert!(declared.max_length.is_none());
    assert!(declared.patterns.is_empty());

    let effective = effective_constraints(&hir.context, &members[0]);
    assert!(effective.min_length.unwrap().origin.is_none());
    assert_eq!(
        effective.max_length.unwrap().origin.unwrap().ident.name,
        "Base"
    );
    assert_eq!(
        effective
            .pattern(PatternDialect::Xsd)
            .unwrap()
            .origin
            .unwrap()
            .ident
            .name,
        "Middle"
    );
    assert_eq!(effective.lower.unwrap().value, &Numeric::Int32(0));

    let base = def(&hir, "Base");
    let base_chain = constraint_chain(&hir.context, base).collect::<Vec<_>>();
    assert_eq!(base_chain.len(), 1);
    assert_eq!(
        effective_constraints(&hir.context, base)
            .max_length
            .unwrap()
            .value,
        9
    );
}

#[test]
fn nearest_declaration_wins_across_chain() {
    let hir = common::parse_and_resolve_successfully(
        r"
        @max(10) @ext::max_length(4) typedef string Inner;
        @max(5) typedef Inner Outer;

        struct S {
            @ext::max_length(2) Outer value;
        };
        ",
    );
    let member = &members(&hir, "S")[0];

    let effective = effective_constraints(&hir.context, member);
    assert_eq!(effective.upper.unwrap().value, &Numeric::Int32(5));
    assert_eq!(effective.upper.unwrap().origin.unwrap().ident.name, "Outer");
    assert_eq!(effective.max_length.unwrap().value, 2);
    assert!(effective.max_length.unwrap().origin.is_none());
}

#[test]
fn chain_stops_at_non_alias_types() {
    let hir = common::parse_and_resolve_successfully(
        r"
        struct Inner { long x; };
        @min(1) typedef Inner Wrapped;

        struct S {
            Wrapped value;
            sequence<Wrapped> values;
        };
        ",
    );
    let members = members(&hir, "S");

    assert_eq!(constraint_chain(&hir.context, &members[0]).count(), 2);
    assert_eq!(constraint_chain(&hir.context, &members[1]).count(), 1);
    assert!(effective_constraints(&hir.context, &members[1]).is_empty());
}

#[test]
fn names_constraint_kinds_canonically() {
    assert_eq!(ConstraintKind::Lower { exclusive: false }.name(), "min");
    assert_eq!(
        ConstraintKind::Upper { exclusive: true }.name(),
        "ext::exclusive_maximum"
    );
    assert_eq!(
        ConstraintKind::Pattern(PatternDialect::Python).name(),
        "ext::pattern_python"
    );
}

#[test]
fn resolves_lengths_through_constants() {
    let hir = common::parse_and_resolve_successfully(
        r"
        const unsigned long BASE = 4;
        const unsigned long LIMIT = BASE;
        const long NEGATIVE = -1;

        struct S {
            @ext::min_length(BASE) @ext::max_length(LIMIT) string a;
            @ext::min_items(LIMIT) sequence<long> b;
            @ext::min_length(NEGATIVE) string c;
        };
        ",
    );
    let members = members(&hir, "S");

    let lengths = declared_constraints(&hir.context, &members[0]);
    assert_eq!(lengths.min_length.unwrap().value, 4);
    assert_eq!(lengths.max_length.unwrap().value, 4);
    let items = declared_constraints(&hir.context, &members[1]);
    assert_eq!(items.min_items.unwrap().value, 4);
    assert!(
        declared_constraints(&hir.context, &members[2])
            .min_length
            .is_none()
    );
}

#[test]
fn fractional_bounds_round_to_admitted_integers() {
    let coerce = |source: BoundSource, value: f64| {
        source.coerce(&Numeric::Double(value), ic_hir::hir::PrimitiveTy::Int32)
    };

    assert_eq!(coerce(BoundSource::Min, 1.5), Some(Numeric::Int32(2)));
    assert_eq!(coerce(BoundSource::Min, -1.5), Some(Numeric::Int32(-1)));
    assert_eq!(coerce(BoundSource::RangeMin, 1.5), Some(Numeric::Int32(2)));
    assert_eq!(coerce(BoundSource::Max, 1.5), Some(Numeric::Int32(1)));
    assert_eq!(coerce(BoundSource::Max, -1.5), Some(Numeric::Int32(-2)));
    assert_eq!(coerce(BoundSource::RangeMax, 1.5), Some(Numeric::Int32(1)));
    assert_eq!(
        coerce(BoundSource::ExclusiveMinimum, 3.5),
        Some(Numeric::Int32(3))
    );
    assert_eq!(
        coerce(BoundSource::ExclusiveMinimum, -3.5),
        Some(Numeric::Int32(-4))
    );
    assert_eq!(
        coerce(BoundSource::ExclusiveMaximum, 3.5),
        Some(Numeric::Int32(4))
    );
    assert_eq!(
        coerce(BoundSource::ExclusiveMaximum, -3.5),
        Some(Numeric::Int32(-3))
    );
    assert_eq!(coerce(BoundSource::Max, 3.0), Some(Numeric::Int32(3)));
    assert_eq!(
        BoundSource::Max.coerce(&Numeric::Double(1.5), ic_hir::hir::PrimitiveTy::Float64),
        Some(Numeric::Double(1.5))
    );
}

#[test]
fn resolves_patterns_through_constants() {
    let hir = common::parse_and_resolve_successfully(
        r#"
        const string BASE = "[a-z]+";
        const string WORD = BASE;

        struct S {
            @ext::pattern_xsd(WORD) string a;
        };
        "#,
    );
    let constraints = declared_constraints(&hir.context, &members(&hir, "S")[0]);

    assert_eq!(
        constraints.pattern(PatternDialect::Xsd).unwrap().regex,
        "[a-z]+"
    );
}
