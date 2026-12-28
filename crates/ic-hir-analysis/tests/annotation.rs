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

use ic_hir::hir::{Def, DefKind, Numeric};
use ic_hir_analysis::annotation::{
    Extensibility, TryConstruct, bit_bound, default_value, doc, extensibility, is_external, is_key,
    is_must_understand, is_nested, is_newtype, is_non_serialized, is_optional, is_value_type,
    max_annotation, max_value, min_annotation, min_value, range_annotation, range_values,
    try_construct, try_construct_annotation,
};

fn def<'a>(hir: &'a ic_hir::ResolvedGraph, name: &str) -> &'a Def {
    hir.context
        .definitions
        .iter()
        .find_map(|(_, def)| (def.ident.name == name).then_some(def))
        .unwrap()
}

#[test]
fn resolves_definition_properties() {
    let hir = common::parse_and_resolve_successfully(
        r"
        @default_nested
        module Outer {
            struct InheritedNested {};
            typedef long NotNestedAlias;
            enum NotNestedEnum { VALUE };
            bitmask NotNestedBitmask { FLAG };
            @nested(FALSE) struct NotNested {};
        };

        @FINAL struct FinalType {};
        @extensibility(MUTABLE) struct MutableType {};
        @appendable struct AppendableType {};
        struct DefaultType {};
        ",
    );

    assert!(is_nested(&hir.context, def(&hir, "InheritedNested")));
    assert!(!is_nested(&hir.context, def(&hir, "NotNestedAlias")));
    assert!(!is_nested(&hir.context, def(&hir, "NotNestedEnum")));
    assert!(!is_nested(&hir.context, def(&hir, "NotNestedBitmask")));
    assert!(!is_nested(&hir.context, def(&hir, "NotNested")));
    assert_eq!(
        extensibility(&hir.context, def(&hir, "FinalType")),
        Extensibility::Final
    );
    assert_eq!(
        extensibility(&hir.context, def(&hir, "MutableType")),
        Extensibility::Mutable
    );
    assert_eq!(
        extensibility(&hir.context, def(&hir, "AppendableType")),
        Extensibility::Appendable
    );
    assert_eq!(
        extensibility(&hir.context, def(&hir, "DefaultType")),
        Extensibility::Appendable
    );
}

#[test]
fn resolves_bounds_annotations() {
    let hir = common::parse_and_resolve_successfully(
        r"
        struct Properties {
            @MIN(-12) @MAX(12) short limits;
            @RANGE(max = 24, min = 12) short bounded;
            long unbounded;
        };
        ",
    );

    let DefKind::Struct(properties) = &def(&hir, "Properties").kind else {
        panic!("Expected struct")
    };
    let limits = &properties.members[0];
    let bounded = &properties.members[1];
    let unbounded = &properties.members[2];

    assert_eq!(min_value(&hir.context, limits), Some(&Numeric::Int32(-12)));
    assert_eq!(max_value(&hir.context, limits), Some(&Numeric::Int32(12)));
    assert_eq!(
        min_annotation(&hir.context, limits).unwrap().args[0].value,
        Numeric::Int32(-12)
    );
    assert_eq!(
        max_annotation(&hir.context, limits).unwrap().args[0].value,
        Numeric::Int32(12)
    );
    assert_eq!(
        range_values(&hir.context, bounded),
        Some((&Numeric::Int32(12), &Numeric::Int32(24)))
    );
    assert_eq!(
        range_annotation(&hir.context, bounded).unwrap().args[0].value,
        Numeric::Int32(12)
    );
    assert_eq!(min_value(&hir.context, unbounded), None);
    assert_eq!(max_value(&hir.context, unbounded), None);
    assert_eq!(range_values(&hir.context, unbounded), None);
    assert!(min_annotation(&hir.context, unbounded).is_none());
    assert!(max_annotation(&hir.context, unbounded).is_none());
    assert!(range_annotation(&hir.context, unbounded).is_none());
}

#[test]
fn resolves_try_construct() {
    let hir = common::parse_and_resolve_successfully(
        r"
        struct Actions {
            @try_construct(DISCARD) long discard;
            @try_construct(USE_DEFAULT) long use_default;
            @try_construct(TRIM) long trim;
            @try_construct long implicit;
            long absent;
        };
        ",
    );

    let DefKind::Struct(actions) = &def(&hir, "Actions").kind else {
        panic!("Expected struct")
    };
    let action = |index: usize| try_construct(&hir.context, &actions.members[index]);

    assert_eq!(action(0), TryConstruct::Discard);
    assert_eq!(action(1), TryConstruct::UseDefault);
    assert_eq!(action(2), TryConstruct::Trim);
    assert_eq!(action(3), TryConstruct::UseDefault);
    assert_eq!(action(4), TryConstruct::Discard);
    assert!(try_construct_annotation(&hir.context, &actions.members[4]).is_none());
}

#[test]
fn bounds_helpers_preserve_constant_references() {
    let hir = common::parse_and_resolve_successfully(
        r"
        const short LOW = 1;
        const short HIGH = 12;
        struct Properties {
            @min(LOW) @max(HIGH) @range(min = LOW, max = HIGH) short value;
        };
        ",
    );

    let DefKind::Struct(properties) = &def(&hir, "Properties").kind else {
        panic!("Expected struct")
    };
    let member = &properties.members[0];
    let low = min_value(&hir.context, member).unwrap();
    let high = max_value(&hir.context, member).unwrap();

    assert!(matches!(low, Numeric::Const(_)));
    assert!(matches!(high, Numeric::Const(_)));
    assert_eq!(range_values(&hir.context, member), Some((low, high)));
    assert_eq!(hir.context.unsigned_value(low), 1);
    assert_eq!(hir.context.unsigned_value(high), 12);
}

#[test]
fn bounds_helpers_inherit_from_aliases_and_ignore_custom_annotations() {
    let hir = common::parse_and_resolve_successfully(
        r"
        module Custom {
            @annotation min { any value; };
            @annotation max { any value; };
            @annotation range { any min; any max; };
        };

        @min(1) @max(12) @range(min = 1, max = 12)
        typedef short Bounded;

        @Custom::min(1) @Custom::max(12) @Custom::range(min = 1, max = 12)
        typedef short CustomBounded;

        struct Properties {
            Bounded inherited;
            @Custom::min(1) @Custom::max(12)
            @Custom::range(min = 1, max = 12) short custom;
            CustomBounded custom_inherited;
        };
        ",
    );

    let alias = def(&hir, "Bounded");
    assert_eq!(min_value(&hir.context, alias), Some(&Numeric::Int32(1)));
    assert_eq!(max_value(&hir.context, alias), Some(&Numeric::Int32(12)));
    assert_eq!(
        range_values(&hir.context, alias),
        Some((&Numeric::Int32(1), &Numeric::Int32(12)))
    );

    let DefKind::Struct(properties) = &def(&hir, "Properties").kind else {
        panic!("Expected struct")
    };
    let inherited = &properties.members[0];
    assert_eq!(min_value(&hir.context, inherited), Some(&Numeric::Int32(1)));
    assert_eq!(
        max_value(&hir.context, inherited),
        Some(&Numeric::Int32(12))
    );
    assert_eq!(
        range_values(&hir.context, inherited),
        Some((&Numeric::Int32(1), &Numeric::Int32(12)))
    );

    for custom in &properties.members[1..] {
        assert_eq!(min_value(&hir.context, custom), None);
        assert_eq!(max_value(&hir.context, custom), None);
        assert_eq!(range_values(&hir.context, custom), None);
        assert!(min_annotation(&hir.context, custom).is_none());
        assert!(max_annotation(&hir.context, custom).is_none());
        assert!(range_annotation(&hir.context, custom).is_none());
    }
}

#[test]
fn default_value_falls_back_to_aliases() {
    let hir = common::parse_and_resolve_successfully(
        r"
        @default(1) typedef long Defaulted;
        typedef Defaulted Inherited;
        typedef Inherited InheritedTwice;
        @default(2) typedef Defaulted Overridden;
        typedef long Plain;

        struct Properties {
            Defaulted direct;
            InheritedTwice chained;
            Overridden nearest_alias;
            @default(3) Defaulted member_override;
            Plain plain_alias;
            long no_alias;
        };

        union Choice switch (long) {
            case 0: Inherited value;
        };

        interface Service {
            attribute Inherited value;
        };
        ",
    );
    let value = |numeric: Option<&Numeric>| numeric.map(|n| hir.context.unsigned_value(n));
    let alias_default = |name: &str| value(default_value(&hir.context, def(&hir, name)));

    assert_eq!(alias_default("Defaulted"), Some(1));
    assert_eq!(alias_default("InheritedTwice"), Some(1));
    assert_eq!(alias_default("Overridden"), Some(2));
    assert_eq!(alias_default("Plain"), None);

    let DefKind::Struct(properties) = &def(&hir, "Properties").kind else {
        panic!("Expected struct")
    };
    let member_default =
        |index: usize| value(default_value(&hir.context, &properties.members[index]));

    assert_eq!(member_default(0), Some(1));
    assert_eq!(member_default(1), Some(1));
    assert_eq!(member_default(2), Some(2));
    assert_eq!(member_default(3), Some(3));
    assert_eq!(member_default(4), None);
    assert_eq!(member_default(5), None);

    let DefKind::Union(choice) = &def(&hir, "Choice").kind else {
        panic!("Expected union")
    };
    assert_eq!(
        value(default_value(&hir.context, &choice.variants[0])),
        Some(1)
    );

    let DefKind::Interface(service) = &def(&hir, "Service").kind else {
        panic!("Expected interface")
    };
    assert_eq!(
        value(default_value(&hir.context, &service.attributes[0])),
        Some(1)
    );
}

#[test]
fn resolves_annotation_properties() {
    let hir = common::parse_and_resolve_successfully(
        r#"
        struct Properties {
            @key long key_value;
            @key(FALSE) long non_key_value;
            @optional long optional_value;
            @optional(FALSE) long required_value;
            @shared long shared_value;
            @shared(FALSE) long direct_value;
            @external long external_value;
            @non_serialized long non_serialized_value;
            @non_serialized(FALSE) long serialized_value;
            @must_understand long understood_value;
            @must_understand(FALSE) long ignored_value;
            @default(42) long defaulted_value;
        };

        @BIT_BOUND(16)
        enum Bounded {
            FIRST,
            SECOND
        };

        @EXTERNAL typedef long ExternalAlias;
        @external(FALSE) typedef long DirectAlias;

        @EXT::NEWTYPE typedef long NewtypeAlias;
        @ext::newtype(FALSE) typedef long PlainAlias;

        @EXT::VALUE_TYPE struct ValueType {};
        @ext::value_type(FALSE) struct ReferenceType {};

        const string DOC_TEXT = "Built-in documentation";
        @DOC(DOC_TEXT) struct Documented {};

        module Custom {
            @annotation doc {
                string text;
            };
        };

        @Custom::doc("Custom documentation") struct CustomDocumented {};

        union Choice switch (@key long) {
            case 0: @optional long value;
        };
        "#,
    );

    let DefKind::Struct(properties) = &def(&hir, "Properties").kind else {
        panic!("Properties is not a struct");
    };
    assert!(is_key(&hir.context, &properties.members[0]));
    assert!(!is_key(&hir.context, &properties.members[1]));
    assert!(is_optional(&hir.context, &properties.members[2]));
    assert!(!is_optional(&hir.context, &properties.members[3]));
    assert!(is_external(&hir.context, &properties.members[4]));
    assert!(!is_external(&hir.context, &properties.members[5]));
    assert!(is_external(&hir.context, &properties.members[6]));
    assert!(is_non_serialized(&hir.context, &properties.members[7]));
    assert!(!is_non_serialized(&hir.context, &properties.members[8]));
    assert!(is_must_understand(&hir.context, &properties.members[9]));
    assert!(!is_must_understand(&hir.context, &properties.members[10]));
    assert_eq!(
        default_value(&hir.context, &properties.members[11])
            .map(|value| hir.context.unsigned_value(value)),
        Some(42)
    );
    assert_eq!(
        bit_bound(&hir.context, def(&hir, "Bounded"))
            .map(|value| hir.context.unsigned_value(value)),
        Some(16)
    );
    assert!(is_external(&hir.context, def(&hir, "ExternalAlias")));
    assert!(!is_external(&hir.context, def(&hir, "DirectAlias")));
    assert!(is_newtype(&hir.context, def(&hir, "NewtypeAlias")));
    assert!(!is_newtype(&hir.context, def(&hir, "PlainAlias")));
    assert!(is_value_type(&hir.context, def(&hir, "ValueType")));
    assert!(!is_value_type(&hir.context, def(&hir, "ReferenceType")));
    assert_eq!(
        doc(&hir.context, &def(&hir, "Documented").annotations[0]).as_deref(),
        Some("Built-in documentation")
    );
    assert_eq!(
        doc(&hir.context, &def(&hir, "CustomDocumented").annotations[0]),
        None
    );

    let DefKind::Union(choice) = &def(&hir, "Choice").kind else {
        panic!("Choice is not a union");
    };
    assert!(is_key(&hir.context, &choice.disc));
    assert!(is_optional(&hir.context, &choice.variants[0]));
}
