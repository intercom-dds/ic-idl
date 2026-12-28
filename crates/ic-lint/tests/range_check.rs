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
fn const_out_of_bounds() {
    let source = r#"
    @min(0.0)
    @max(3.1415926535)
    typedef double baz;

    const baz II_XXII = -2.22;
"#;

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn default_out_of_bounds() {
    let source = r#"
    @min(0.0)
    @max(3.1415926535)
    typedef double baz;
    struct Data {
        @default(-42.0) baz baz2;
    };
"#;

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn values_within_range_are_valid() {
    let source = r"
    @min(0.0)
    @max(3.0)
    typedef double baz;

    const baz INSIDE = 1.0;
    const baz AT_MIN = 0.0;
    const baz AT_MAX = 3.0;

    struct Data {
        @default(0.0) baz lower;
        @default(3.0) baz upper;
    };
";

    let output = test_lint_hir(source);
    assert!(output.is_empty(), "expected no warnings, got:\n{output}");
}

#[test]
fn const_above_max() {
    let source = r"
    @min(0.0)
    @max(3.0)
    typedef double baz;

    const baz TOO_LARGE = 4.0;
";

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}

#[test]
fn range_annotation_bounds() {
    let source = r"
    @range(min = 0, max = 10)
    typedef long ranged;

    const ranged TOO_LARGE = 11;

    struct Data {
        @default(-1) ranged too_small;
    };
";

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}

#[test]
fn integer_out_of_bounds() {
    let source = r"
    @min(0)
    @max(10)
    typedef long bounded;

    const bounded NEGATIVE = -1;
";

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}

#[test]
fn integer_bound_on_floating_type() {
    let source = r"
    @min(0)
    typedef double positive;

    const positive NEGATIVE = -0.5;
";

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}

#[test]
fn floating_bound_on_integer_type() {
    let source = r"
    @max(2.5)
    typedef long small;

    const small TOO_LARGE = 3;
";

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}

#[test]
fn default_out_of_member_bounds() {
    let source = r"
    struct Data {
        @min(0) @default(-1) long value;
    };
";

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}

#[test]
fn discriminator_default_out_of_bounds() {
    let source = r"
    @min(0)
    typedef long positive;

    union Choice switch (@default(-1) positive) {
        case 1: long value;
    };
";

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}

#[test]
fn inherited_default_out_of_member_bounds() {
    let source = r"
    @default(5)
    typedef long defaulted;

    struct Data {
        @max(3) defaulted value;
    };
";

    let output = test_lint_hir(source);
    assert!(!output.is_empty(), "expected a diagnostic");
    assert_snapshot!(output);
}

#[test]
fn enumerators_are_not_range_checked() {
    let source = r"
    enum Color {
        RED,
        GREEN
    };

    const Color FAVORITE = GREEN;
";

    let output = test_lint_hir(source);
    assert!(output.is_empty(), "expected no warnings, got:\n{output}");
}
