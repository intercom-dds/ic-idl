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

use insta::assert_snapshot;

mod common;
use common::test_lint_hir;

#[test]
fn valid_range() {
    let source = r"
module MyModule {
    struct Temperature {
        @range(min=-273, max=1000) long celsius;
        @range(min='a', max='z') char lowercase;
        @range(min=-1.5, max=1.5) double normalized;
    };
};
";

    let output = common::lint_hir(source);
    assert!(output.warnings.is_empty());
    assert!(output.errors.is_empty());
}

#[test]
fn valid_min_max() {
    let source = r"
module MyModule {
    struct Age {
        @min(0) @max(150) short years;
    };
};
";

    let output = test_lint_hir(source);
    assert!(
        output.is_empty(),
        "Expected no warnings for valid min/max, but got: {output}"
    );
}

#[test]
fn float_to_integer_bounds() {
    let source = r"
struct Good {
    @min(-23.75) @max(23.75) short limits;
    @range(min = -23.75, max = 23.75) short bounded;
};
";

    assert_eq!(test_lint_hir(source), "");
}

#[test]
fn invalid_float_to_integer_bounds() {
    let source = r"
struct Bad {
    @min(-32769.0) @max(32768.0) short limits;
    @range(min = -1.0, max = 65536.0) unsigned short bounded;
    @min(1.5) char character;
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn inverted_range() {
    let source = r"
module MyModule {
    struct BadRange {
        @range(min=100, max=0) long value;
    };
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn inverted_min_max() {
    let source = r"
module MyModule {
    struct BadMinMax {
        @min(100) @max(50) long value;
    };
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn inverted_float_range() {
    let source = r"
module MyModule {
    struct BadRange {
        @range(min=1.5, max=-1.5) double value;
    };
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn malformed_float_range() {
    let source = r#"
module MyModule {
    struct BadRange {
        @range(min="not a number", max=1.0) double value;
    };
};
"#;

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn malformed_range() {
    let source = r#"
module MyModule {
    struct MalformedRange {
        @range(min="not a number") long value;
    };
};
"#;

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn malformed_min() {
    let source = r#"
module MyModule {
    struct MalformedMin {
        @min("not a number") long value;
    };
};
"#;

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn malformed_exclusive_minimum() {
    let source = r#"
module MyModule {
    struct MalformedExclusiveMin {
        @ext::exclusive_minimum("not a number") long value;
    };
};
"#;

    assert_snapshot!(test_lint_hir(source));

    let valid = r"
module MyModule {
    struct GoodExclusiveMin {
        @ext::exclusive_minimum(5) long value;
    };
};
";

    let output = test_lint_hir(valid);
    assert!(
        output.is_empty(),
        "Expected no diagnostics for valid exclusive_minimum, but got: {output}"
    );
}

#[test]
fn range_with_only_min() {
    let source = r"
module MyModule {
    struct RangeOnlyMin {
        @range(min=0) unsigned long count;
    };
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn range_with_only_max() {
    let source = r"
module MyModule {
    struct RangeOnlyMax {
        @range(max=100) long percentage;
    };
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn multiple_ranges() {
    let source = r"
module MyModule {
    struct MultipleRanges {
        @range(min=0, max=100) @range(min=10, max=90) long value;
    };
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn range_on_struct() {
    let source = r"
module MyModule {
    @range(min=0, max=100)
    struct Percentage {
        long value;
    };
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn range_on_const() {
    let source = r"
module MyModule {
    @range(min=0, max=100)
    const long MAX_PERCENTAGE = 100;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn max_exceeds_type_bounds() {
    let source = r"
module MyModule {
    struct BadMax {
        @max(299) octet value;
    };
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn min_below_type_bounds() {
    let source = r"
module MyModule {
    struct BadMin {
        @min(-1) char value;
    };
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn range_exceeds_type_bounds() {
    let source = r"
module MyModule {
    struct BadRange {
        @range(min=-1, max=300) octet value;
    };
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn valid_type_bounds() {
    let source = r"
module MyModule {
    struct GoodBounds {
        @min(0) @max(255) octet byte_value;
        @range(min=0, max=127) char char_value;
        @range(min=-32768, max=32767) short short_value;
        @range(min=0, max=65535) unsigned short ushort_value;
    };
};
";

    let output = common::lint_hir(source);
    assert!(output.warnings.is_empty());
    assert!(output.errors.is_empty());
}

#[test]
fn valid_64_bit_bounds() {
    let source = r"
module MyModule {
    const uint64 MAX_VALUE = 18446744073709551615;
    typedef uint64 Counter;

    struct GoodBounds {
        @range(min=0, max=18446744073709551615) uint64 full_range;
        @range(min=9223372036854775808, max=MAX_VALUE) Counter upper_range;
        @min(9223372036854775808) @max(18446744073709551615) uint64 upper_bounds;
        @range(min=-9223372036854775808, max=9223372036854775807) int64 signed_range;
    };
};
";

    let output = test_lint_hir(source);
    assert!(
        output.is_empty(),
        "Expected no diagnostics, but got: {output}"
    );
}

#[test]
fn inverted_uint64_bounds() {
    let source = r"
module MyModule {
    struct BadBounds {
        @range(min=18446744073709551615, max=9223372036854775808) uint64 inverted_range;
        @min(18446744073709551615) @max(9223372036854775808) uint64 inverted_bounds;
    };
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn uint64_values_exceed_signed_bounds() {
    let source = r"
module MyModule {
    struct BadBounds {
        @range(min=0, max=18446744073709551615) int64 range_value;
        @max(9223372036854775808) int64 max_value;
    };
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn char_exceeds_max_bounds() {
    let source = r"
module MyModule {
    struct BadChar {
        @max(200) char value;
    };
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn typedef_exceeds_type_bounds() {
    let source = r"
module MyModule {
    typedef octet Byte;

    struct BadTypedef {
        @range(min=-1, max=300) Byte value;
    };
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn nested_typedef_exceeds_type_bounds() {
    let source = r"
module MyModule {
    typedef short Small;
    typedef Small Smaller;

    struct BadNestedTypedef {
        @min(-40000) @max(40000) Smaller value;
    };
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn typedef_within_type_bounds() {
    let source = r"
module MyModule {
    typedef octet Byte;
    typedef Byte Alias;

    struct GoodTypedef {
        @range(min=0, max=255) Byte value;
        @min(10) @max(20) Alias other;
    };
};
";
    let output = test_lint_hir(source);
    assert!(
        output.is_empty(),
        "Expected no warnings for in-bounds typedef, but got: {output}"
    );
}

#[test]
fn typedef_alias_declaration_bounds() {
    let source = r"
module MyModule {
    typedef octet Byte;

    @max(256)
    typedef Byte Level;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn test_positive_min_works() {
    let source = r"
module MyModule {
    struct TestPositive {
        @min(10) octet value;
    };
};
";
    let output = test_lint_hir(source);
    assert!(
        output.is_empty(),
        "Expected no warnings for positive min, but got: {output}"
    );
}

#[test]
fn exclusive_minimum_equal_to_max_is_empty() {
    let source = r"
struct Foo {
    @ext::exclusive_minimum(5) @max(5) long value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn exclusive_maximum_equal_to_min_is_empty() {
    let source = r"
struct Foo {
    @min(5) @ext::exclusive_maximum(5) long value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn adjacent_exclusive_integer_bounds_are_empty() {
    let source = r"
struct Foo {
    @ext::exclusive_minimum(4) @ext::exclusive_maximum(5) long value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn exclusive_float_bounds_equal_are_empty() {
    let source = r"
struct Foo {
    @ext::exclusive_minimum(0.5) @max(0.5) double value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn exclusive_minimum_at_type_maximum() {
    let source = r"
struct Foo {
    @ext::exclusive_minimum(255) octet value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn exclusive_maximum_at_type_minimum() {
    let source = r"
struct Foo {
    @ext::exclusive_maximum(0) octet unsigned_value;
    @ext::exclusive_maximum(-2147483648) long signed_value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn member_bound_contradicts_typedef_bound() {
    let source = r"
@max(5) typedef long Small;

struct Foo {
    @ext::exclusive_minimum(10) Small value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn member_bound_contradicts_nested_typedef_bound() {
    let source = r"
@min(5) typedef long Small;
typedef Small Smaller;

struct Foo {
    @ext::exclusive_maximum(5) Smaller value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn member_bound_with_typedef_range_reports_only_duplicate_bounds() {
    let source = r"
@range(min = 0, max = 5) typedef long Small;

struct Foo {
    @ext::exclusive_maximum(0) Small value;
};
";
    let output = test_lint_hir(source);
    assert!(output.contains("duplicate-bounds"), "{output}");
    assert!(!output.contains("range-bound"), "{output}");
}

#[test]
fn inclusive_member_bound_contradicts_typedef_bound() {
    let source = r"
@max(5) typedef long Small;

struct Foo {
    @min(10) Small value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn contradictory_typedefs_report_once() {
    let source = r"
@max(5) typedef long Small;
@min(10) typedef Small Broken;

struct Foo {
    Broken value;
};
";
    let output = test_lint_hir(source);
    assert_eq!(output.matches("range-bound").count(), 1, "{output}");
}

#[test]
fn malformed_exclusive_minimum_on_valuetype_member() {
    let source = r#"
valuetype Foo {
    @ext::exclusive_minimum("x") public long value;
};
"#;
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn malformed_exclusive_maximum_on_annotation_member() {
    let source = r#"
@annotation Foo {
    @ext::exclusive_maximum("x") long value;
};
"#;
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn satisfiable_exclusive_bounds_are_accepted() {
    let source = r"
@max(10) typedef long Small;

struct Foo {
    @ext::exclusive_minimum(4) @max(5) long a;
    @min(4) @ext::exclusive_maximum(5) long b;
    @ext::exclusive_minimum(0.0) @max(0.5) double c;
    @ext::exclusive_minimum(254) octet d;
    @ext::exclusive_maximum(1) octet e;
    @ext::exclusive_minimum(9) Small f;
};
";
    let output = test_lint_hir(source);
    assert!(output.is_empty(), "{output}");
}

#[test]
fn numeric_bounds_on_non_numeric_types() {
    let source = r"
struct Inner { long x; };

struct Foo {
    @min(1) string a;
    @ext::exclusive_maximum(1) sequence<long> b;
    @range(min = 0, max = 1) boolean c;
    @max(1) Inner d;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn numeric_bounds_on_numeric_types_are_accepted() {
    let source = r"
enum Color { RED, GREEN, BLUE };
typedef long Counter;

struct Foo {
    @min(1) Color color;
    @max('z') char letter;
    @ext::exclusive_maximum(255) octet byte;
    @min(1) fixed<5, 2> amount;
    @ext::exclusive_minimum(0) double precise;
    @max(10) Counter counter;
};
";
    let output = test_lint_hir(source);
    assert!(output.is_empty(), "{output}");
}

#[test]
fn numeric_bound_on_non_numeric_typedef() {
    let source = r"
@min(1) typedef string Name;
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn exclusive_bound_leaves_no_enumerator() {
    let source = r"
enum E { A, B };

struct Foo {
    @ext::exclusive_minimum(1) E value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn inherited_bounds_leave_no_enumerator() {
    let source = r"
enum E { @value(0) A, @value(10) B };
@ext::exclusive_minimum(A) typedef E High;
@ext::exclusive_minimum(B) typedef E Empty;

struct Foo {
    @max(9) High value;
    @max(20) Empty unchanged;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn enum_bounds_with_valid_enumerators_are_accepted() {
    let source = r"
enum E { A, B, C };

struct Foo {
    @ext::exclusive_minimum(A) @max(C) E a;
    @min(1) @ext::exclusive_maximum(2) E b;
};
";
    let output = test_lint_hir(source);
    assert!(output.is_empty(), "{output}");
}

#[test]
fn adjacent_exclusive_double_bounds_are_empty() {
    let source = r"
struct Foo {
    @ext::exclusive_minimum(1.0) @ext::exclusive_maximum(1.0000000000000002) double value;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn adjacent_exclusive_float_bounds_use_single_precision() {
    let source = r"
struct Foo {
    @ext::exclusive_minimum(1.0) @ext::exclusive_maximum(1.0000001) float narrow;
    @ext::exclusive_minimum(1.0) @ext::exclusive_maximum(1.0000001) double wide;
};
";
    let output = test_lint_hir(source);
    assert_eq!(output.matches("range-bound").count(), 1, "{output}");
    assert!(output.contains("float narrow"), "{output}");
}

#[test]
fn fractional_bounds_on_integers_keep_admitted_values() {
    let source = r"
struct Good {
    @ext::exclusive_minimum(-3.5) @ext::exclusive_maximum(3.5) long symmetric;
    @min(2.5) @max(3.5) long single;
    @ext::exclusive_minimum(2.5) @ext::exclusive_maximum(3.5) long exclusive_single;
    @min(-3.5) @max(-2.5) long negative;
};
";
    let output = test_lint_hir(source);
    assert!(output.is_empty(), "{output}");
}

#[test]
fn fractional_bounds_on_integers_leave_no_values() {
    let source = r"
struct Bad {
    @min(1.5) @max(1.2) long inclusive;
    @ext::exclusive_minimum(0.5) @ext::exclusive_maximum(1) long exclusive;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn element_bounds_are_declared_on_element_typedef() {
    let source = r"
@range(min = 0, max = 10) typedef long Cell;
typedef Cell Row[4];

struct Good {
    Cell cells[4];
    Row row;
    sequence<Cell> samples;
};
";
    let output = test_lint_hir(source);
    assert!(output.is_empty(), "{output}");
}

#[test]
fn numeric_bounds_on_arrays_and_sequences() {
    let source = r"
typedef long Row[4];

struct Bad {
    @range(min = 0, max = 10) long cells[4];
    @min(0) Row row;
    @max(100) sequence<short> samples;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn exclusive_bounds_adjacent_to_type_range() {
    let source = r"
struct Good {
    @ext::exclusive_minimum(-1) unsigned long count;
    @ext::exclusive_maximum(256) octet byte;
    @ext::exclusive_minimum(-1) @ext::exclusive_maximum(256) octet full;
};
";
    let output = test_lint_hir(source);
    assert!(output.is_empty(), "{output}");
}

#[test]
fn exclusive_bounds_beyond_type_range() {
    let source = r"
struct Bad {
    @ext::exclusive_minimum(-2) unsigned long count;
    @ext::exclusive_maximum(257) octet byte;
    @ext::exclusive_maximum(-1) octet below;
    @ext::exclusive_minimum(256) octet above;
};
";
    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn fractional_bounds_on_fixed_are_accepted() {
    let source = r"
struct Good {
    @ext::exclusive_minimum(1.25) fixed<5, 2> exclusive;
    @min(1.25) @max(2.5) fixed<5, 2> inclusive;
    @range(min = 0.5, max = 9.5) fixed<5, 2> ranged;
    @min(1) @max(2) fixed<5, 2> whole;
};
";
    let output = test_lint_hir(source);
    assert!(output.is_empty(), "{output}");
}

#[test]
fn empty_bounds_on_fixed() {
    let source = r"
struct Bad {
    @min(3.5) @max(1.5) fixed<5, 2> inverted;
    @ext::exclusive_minimum(1.25) @max(1.25) fixed<5, 2> excluded;
};
";
    assert_snapshot!(test_lint_hir(source));
}
