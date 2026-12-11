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

use insta::assert_snapshot;

mod common;
use common::test_lint_hir;

#[test]
fn valid_constraints_are_accepted() {
    let source = r#"
@ext::min_length(3) @ext::max_length(24) typedef string<32> Name;
@ext::pattern(value = "^[A-Z]+$", kind = ECMA262) typedef string Code;
typedef Name ShortName;

struct Foo {
    @ext::min_length(1) @ext::max_length(1) string single;
    Name name;
    ShortName short_name;
    @ext::pattern(value = "^[A-Z]+$", kind = PYTHON) @ext::pattern(value = "[A-Z]+", kind = XSD) wstring code;
    @ext::min_items(2) sequence<long, 16> readings;
    @ext::min_items(16) sequence<long, 16> full;
    @ext::min_items(5) sequence<long> unbounded;
    @ext::min_length(5) string<5> exact;
};
"#;
    let output = test_lint_hir(source);
    assert!(output.is_empty(), "{output}");
}

#[test]
fn string_annotations_on_non_string() {
    let source = r#"
struct Foo {
    @ext::min_length(1) long a;
    @ext::max_length(1) sequence<char> b;
    @ext::pattern(value = "^x$", kind = ECMA262) octet c;
};
"#;
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn min_items_on_non_sequence() {
    let source = r"
typedef long Numbers[4];

struct Foo {
    @ext::min_items(1) string a;
    @ext::min_items(1) Numbers b;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn min_length_greater_than_max_length() {
    let source = r"
struct Foo {
    @ext::min_length(10) @ext::max_length(5) string value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn min_length_contradicts_typedef_max_length() {
    let source = r"
@ext::max_length(5) typedef string Short;
typedef Short Shorter;

struct Foo {
    @ext::min_length(10) Shorter value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn contradictory_typedefs_report_once() {
    let source = r"
@ext::max_length(5) typedef string Short;
@ext::min_length(10) typedef Short Broken;

struct Foo {
    Broken value;
};
";
    let output = test_lint_hir(source);
    assert_eq!(
        output.matches("validation-constraint").count(),
        1,
        "{output}"
    );
}

#[test]
fn min_length_exceeds_string_bound() {
    let source = r"
struct Foo {
    @ext::min_length(9) string<8> value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn min_items_exceeds_sequence_bound() {
    let source = r"
typedef sequence<long, 4> Small;

struct Foo {
    @ext::min_items(5) Small value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn constraints_on_annotation_and_valuetype_members() {
    let source = r"
@annotation Foo {
    @ext::min_length(1) long value;
};

valuetype Bar {
    @ext::min_items(1) public string value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn fully_scoped_spelling_reports_canonical_name() {
    let source = r"
struct Foo {
    @::ext::min_length(1) long value;
};
";
    let output = test_lint_hir(source);
    assert!(
        output.contains("@ext::min_length applies only to string types"),
        "{output}"
    );
}

#[test]
fn max_length_repeated_on_member_and_typedef() {
    let source = r"
@ext::max_length(64) typedef string Name;

struct Foo {
    @ext::max_length(32) Name value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn pattern_kind_repeated_across_nested_typedefs() {
    let source = r#"
@ext::pattern(value = "^[a-z]+$", kind = PYTHON) typedef string Lower;
typedef Lower Word;
@ext::pattern(value = "^[a-z]{1,4}$", kind = PYTHON) typedef Word ShortWord;
"#;
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn repetition_is_reported_once_at_its_introduction() {
    let source = r"
@ext::min_items(1) typedef sequence<long> Base;
@ext::min_items(2) typedef Base Middle;

struct Foo {
    Middle values;
};
";
    let output = test_lint_hir(source);
    assert_eq!(
        output.matches("validation-constraint").count(),
        1,
        "{output}"
    );
}

#[test]
fn different_constraints_along_chain_are_accepted() {
    let source = r#"
@ext::pattern(value = "^[a-z]+$", kind = ECMA262) @ext::max_length(64) typedef string Name;

struct Foo {
    @ext::pattern(value = "^[a-z]+$", kind = PYTHON) @ext::min_length(1) Name value;
};
"#;
    let output = test_lint_hir(source);
    assert!(output.is_empty(), "{output}");
}

#[test]
fn constant_lengths_are_checked() {
    let source = r"
const unsigned long MIN_LENGTH = 9;
const unsigned long MAX_LENGTH = 2;
const unsigned long ITEMS = 5;

struct Foo {
    @ext::min_length(MIN_LENGTH) @ext::max_length(MAX_LENGTH) string name;
    @ext::min_items(ITEMS) sequence<long, 3> readings;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn constant_lengths_are_accepted() {
    let source = r"
const unsigned long MIN_LENGTH = 2;
const unsigned long MAX_LENGTH = 9;

struct Foo {
    @ext::min_length(MIN_LENGTH) @ext::max_length(MAX_LENGTH) string name;
    @ext::min_items(MIN_LENGTH) sequence<long, 3> readings;
};
";
    let output = test_lint_hir(source);
    assert!(output.is_empty(), "{output}");
}

#[test]
fn negative_constant_lengths_are_rejected() {
    let source = r"
const long NEGATIVE = -4;

struct Foo {
    @ext::min_length(NEGATIVE) string a;
    @ext::max_length(NEGATIVE) string b;
    @ext::min_items(NEGATIVE) sequence<long> c;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn type_bound_is_checked_against_matching_constraint() {
    let source = r"
struct Foo {
    @ext::min_items(5) string<3> a;
    @ext::min_length(20) sequence<long, 10> b;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn constant_pattern_repeated_across_typedefs() {
    let source = r#"
const string LOWERCASE = "[a-z]+";

@ext::pattern(value = LOWERCASE, kind = XSD) typedef string Word;
@ext::pattern(value = "[a-z]{3}", kind = XSD) typedef Word Code;
"#;
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn pattern_kind_repeated_on_same_declaration() {
    let source = r#"
@ext::pattern(value = "[a-z]+", kind = XSD)
@ext::pattern(value = "^[a-z]+$", kind = ECMA262)
@ext::pattern(value = "[A-Z]+", kind = XSD)
typedef string Word;

struct Foo {
    @ext::pattern(value = "a", kind = PYTHON) @ext::pattern(value = "b", kind = PYTHON) string code;
};
"#;
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn pattern_kind_must_be_a_pattern_kind() {
    let source = r#"
struct Foo {
    @ext::pattern(value = "a", kind = 7) string code;
};
"#;
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn pattern_requires_kind() {
    let source = r#"
struct Foo {
    @ext::pattern("a") string positional;
    @ext::pattern(value = "a") string named;
};
"#;
    assert_snapshot!(test_lint_hir(source));
}
