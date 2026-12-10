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

#include <doctest/doctest.h>

#include <cstdint>
#include <type_traits>

#include "bitmasks.h"
#include "enums.h"
#include "exceptions.h"
#include "structs.h"
#include "unions.h"
#include "valuetypes.h"

using ic_cts::TypeTraits;

template <typename Traits, typename = void>
constexpr bool has_struct_flag = false;

template <typename Traits>
constexpr bool has_struct_flag<Traits, std::void_t<decltype(Traits::is_struct)>> = true;

TEST_CASE("struct_type_traits" * doctest::test_suite("typetraits")) {
    CHECK(TypeTraits<struct_types::Point>::is_struct);
}

TEST_CASE("union_type_traits" * doctest::test_suite("typetraits")) {
    CHECK(TypeTraits<union_types::IntOrString>::is_union);
}

TEST_CASE("enum_type_traits" * doctest::test_suite("typetraits")) {
    CHECK(TypeTraits<enum_types::Color>::is_enum);
}

TEST_CASE("exception_type_traits" * doctest::test_suite("typetraits")) {
    using Traits = TypeTraits<exception_types::SimpleError>;
    CHECK(Traits::is_exception);
    CHECK_FALSE(has_struct_flag<Traits>);
}

TEST_CASE("valuetype_type_traits" * doctest::test_suite("typetraits")) {
    using Traits = TypeTraits<valuetype_types::SimpleValue>;
    CHECK(Traits::is_valuetype);
    CHECK_FALSE(has_struct_flag<Traits>);
}

TEST_CASE("bitmask_type_traits_with_explicit_bit_bound" * doctest::test_suite("typetraits")) {
    using Traits = TypeTraits<bitmask_types::BitBoundFlags>;
    CHECK(Traits::is_bitmask);
    CHECK(Traits::bit_bound::value == 7);
    CHECK(std::is_same_v<Traits::underlying_type, std::uint8_t>);
}

TEST_CASE("bitmask_type_traits_with_default_bit_bound" * doctest::test_suite("typetraits")) {
    using Traits = TypeTraits<bitmask_types::Permissions>;
    CHECK(Traits::bit_bound::value == 32);
    CHECK(std::is_same_v<Traits::underlying_type, std::uint32_t>);
}
