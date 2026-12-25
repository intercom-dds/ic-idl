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

mod common;

use common::{test_lint, test_lint_hir};
use insta::assert_snapshot;

#[test]
fn accepts_declared_targets() {
    let source = r"
@ext::annotation_target(STRUCT_DEF | UNION_DEF)
@annotation aggregate_only {};

@aggregate_only
struct Foo {};

@aggregate_only
union Bar switch (long) {
    case 0: long value;
};
";

    let output = test_lint_hir(source);
    assert!(output.is_empty(), "expected no warnings, got:\n{output}");
}

#[test]
fn rejects_undeclared_targets() {
    let source = r"
@ext::annotation_target(STRUCT_DEF | UNION_DEF)
@annotation aggregate_only {};

@aggregate_only
module invalid_module {};

struct Foo {
    @aggregate_only long invalid_member;
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn recognizes_shorthand_target_meta_annotation() {
    let source = r"
module ext {
    @annotation_target(STRUCT_DEF)
    @annotation struct_only {};
};

@ext::struct_only
module Invalid {};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn annotations_without_target_are_unrestricted() {
    let source = r"
@annotation unrestricted {};

@unrestricted
module Fine {
    @unrestricted
    struct AlsoFine {
        @unrestricted long value;
    };
};
";

    let output = test_lint_hir(source);
    assert!(output.is_empty(), "expected no warnings, got:\n{output}");
}

#[test]
fn validates_preserved_member_kinds() {
    let source = r"
@ext::annotation_target(ANNOTATION_MEMBER | PROTOTYPE | ATTRIBUTE_DEF)
@annotation members_only {};

@annotation configured {
    @members_only long value;
};

interface Service {
    @members_only void call();
    @members_only attribute long value;
};
";

    let output = test_lint_hir(source);
    assert!(output.is_empty(), "expected no warnings, got:\n{output}");
}

#[test]
fn rejects_annotations_on_prototype_parameters() {
    let source = r"
interface Service {
    void call(@key in long value);
};
";

    assert_snapshot!(test_lint(source));
}

#[test]
fn rejects_optional_alias_as_union_discriminator() {
    let source = r"
@optional typedef long OptionalLong;

union OptionalDisc switch (OptionalLong) {
    case 1: string value;
};
";

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}

#[test]
fn rejects_external_alias_as_union_discriminator() {
    let source = r"
@external typedef long ExternalLong;

union ExternalDisc switch (ExternalLong) {
    case 1: string value;
};
";

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}

#[test]
fn rejects_bound_aliases_as_union_discriminator() {
    let source = r#"
@min(1) typedef long MinLong;
@max(5) typedef long MaxLong;
@range(min = 1, max = 5) typedef long RangeLong;
@unit("m") typedef long UnitLong;

union MinDisc switch (MinLong) { case 1: long value; };
union MaxDisc switch (MaxLong) { case 1: long value; };
union RangeDisc switch (RangeLong) { case 1: long value; };
union UnitDisc switch (UnitLong) { case 1: long value; };
"#;

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}

#[test]
fn accepts_discriminator_annotations_through_aliases() {
    let source = r"
@default(1) typedef long DefaultLong;
@try_construct(TRIM) typedef long TryConstructLong;

union DefaultDisc switch (DefaultLong) { case 1: long value; };
union TryConstructDisc switch (TryConstructLong) { case 1: long value; };
";

    let output = test_lint_hir(source);
    assert!(
        !output.contains("annotation-target"),
        "expected no annotation-target warnings, got:\n{output}"
    );
}

#[test]
fn rejects_member_annotation_aliases_on_attributes() {
    let source = r"
@optional typedef long OptionalLong;
@external typedef long ExternalLong;
@min(1) typedef long MinLong;
@default(1) typedef long DefaultLong;

interface Service {
    attribute OptionalLong optional_value;
    attribute ExternalLong external_value;
    attribute MinLong min_value;
    attribute DefaultLong default_value;
};
";

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}

#[test]
fn accepts_member_annotation_aliases_on_operations() {
    let source = r"
@optional typedef long OptionalLong;
@external typedef long ExternalLong;
@range(min = 1, max = 5) typedef long RangeLong;

interface Service {
    OptionalLong optional_result();
    ExternalLong external_result();
    void call(in OptionalLong a, in ExternalLong b, in RangeLong c);
};
";

    let output = test_lint_hir(source);
    assert!(output.is_empty());
}

#[test]
fn rejects_try_construct_alias_on_unsupported_members() {
    let source = r"
@try_construct(TRIM) typedef string TryConstructString;

exception Failure {
    TryConstructString reason;
};

valuetype Value {
    public TryConstructString text;
};

@annotation configured {
    TryConstructString text;
};
";

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}
