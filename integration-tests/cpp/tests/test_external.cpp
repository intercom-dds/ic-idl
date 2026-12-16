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
#include <ic_cts/json_serializer.h>

#include <cstdint>
#include <memory>
#include <optional>
#include <sstream>
#include <stdexcept>
#include <string>

#include "annotations.h"
#include "unions.h"

namespace {

using annotation_types::NestedStruct;
using annotation_types::SharedRefs;
using union_types::ExternalData;
using union_types::StructDefaults;
using ExternalUnion = union_types::DefaultCaseExternalVariant;

StructDefaults make_struct(std::optional<int32_t> a_external, int32_t a_last) {
    return StructDefaults(
        1, a_external ? std::make_unique<ExternalData>(*a_external) : nullptr, a_last
    );
}

SharedRefs make_refs(std::optional<int32_t> a_last) {
    return SharedRefs(
        std::make_unique<std::string>("same"),
        a_last ? std::make_unique<NestedStruct>(*a_last, 0) : nullptr
    );
}

ExternalUnion make_union(std::optional<bool> a_external) {
    ExternalUnion value;
    value.other(a_external ? std::make_unique<bool>(*a_external) : nullptr, 10);
    return value;
}

}  // namespace

TEST_CASE("external_member_copy" * doctest::test_suite("external")) {
    const auto value = make_struct(5, 1);
    const StructDefaults value_copy(value);
    REQUIRE(value_copy.external_data != nullptr);
    CHECK(value_copy.external_data != value.external_data);
    CHECK(value_copy.external_data->number == 5);

    const auto null = make_struct(std::nullopt, 1);
    const StructDefaults null_copy(null);
    CHECK(null_copy.external_data == nullptr);
}

TEST_CASE("external_member_assignment" * doctest::test_suite("external")) {
    const auto value = make_struct(5, 1);
    const auto null = make_struct(std::nullopt, 1);
    StructDefaults target;

    target = null;
    CHECK(target.external_data == nullptr);

    target = value;
    REQUIRE(target.external_data != nullptr);
    CHECK(target.external_data != value.external_data);
    CHECK(target.external_data->number == 5);
}

TEST_CASE("external_member_comparison" * doctest::test_suite("external")) {
    CHECK(make_struct(5, 1) == make_struct(5, 1));
    CHECK(make_struct(5, 1) != make_struct(6, 1));
    CHECK(make_struct(5, 2) < make_struct(6, 1));

    CHECK(make_struct(std::nullopt, 1) == make_struct(std::nullopt, 1));
    CHECK(make_struct(std::nullopt, 1) != make_struct(std::nullopt, 2));
    CHECK(make_struct(std::nullopt, 1) < make_struct(std::nullopt, 2));

    CHECK(make_struct(std::nullopt, 1) != make_struct(5, 1));
    CHECK(make_struct(std::nullopt, 2) < make_struct(5, 1));
    CHECK_FALSE(make_struct(5, 1) < make_struct(std::nullopt, 2));
}

TEST_CASE("external_last_member_comparison" * doctest::test_suite("external")) {
    CHECK(make_refs(5) == make_refs(5));
    CHECK(make_refs(5) != make_refs(6));
    CHECK(make_refs(5) < make_refs(6));
    CHECK_FALSE(make_refs(6) < make_refs(5));

    CHECK(make_refs(std::nullopt) == make_refs(std::nullopt));
    CHECK_FALSE(make_refs(std::nullopt) < make_refs(std::nullopt));

    CHECK(make_refs(std::nullopt) != make_refs(5));
    CHECK(make_refs(5) != make_refs(std::nullopt));
    CHECK(make_refs(std::nullopt) < make_refs(5));
    CHECK_FALSE(make_refs(5) < make_refs(std::nullopt));
}

TEST_CASE("external_member_serialize_null" * doctest::test_suite("external")) {
    std::ostringstream stream;
    CHECK_THROWS_WITH_AS(
        ic_cts::marshal_json(stream, make_struct(std::nullopt, 1)),
        "external_data cannot be null",
        std::runtime_error
    );
}

TEST_CASE("external_member_deserialize_invalid" * doctest::test_suite("external")) {
    std::istringstream stream(R"({"external_data": {"number": "bad"}})");
    StructDefaults value;
    CHECK_THROWS_AS(ic_cts::unmarshal_json(stream, value), std::runtime_error);
}

TEST_CASE("external_member_deserialize_skip_missing" * doctest::test_suite("external")) {
    std::istringstream stream("{}");
    auto value = make_struct(42, 1);
    const ic_cts::SerializerFlags flags = ic_cts::SERIALIZER_SKIP_MISSING;
    ic_cts::unmarshal_json(stream, value, flags);
    REQUIRE(value.external_data != nullptr);
    CHECK(value.external_data->number == 42);
}

TEST_CASE("external_member_deserialize_missing" * doctest::test_suite("external")) {
    std::istringstream stream("{}");
    auto value = make_struct(std::nullopt, 1);
    ic_cts::unmarshal_json(stream, value);
    REQUIRE(value.external_data != nullptr);
    CHECK(value.external_data->number == 0);
}

TEST_CASE("external_variant_copy" * doctest::test_suite("external")) {
    const auto value = make_union(true);
    const ExternalUnion value_copy(value);
    REQUIRE(value_copy.other() != nullptr);
    CHECK(value_copy.other() != value.other());
    CHECK(*value_copy.other() == true);

    const auto null = make_union(std::nullopt);
    const ExternalUnion null_copy(null);
    CHECK(null_copy.other() == nullptr);
}

TEST_CASE("external_variant_assignment" * doctest::test_suite("external")) {
    const auto value = make_union(true);
    const auto null = make_union(std::nullopt);
    ExternalUnion target;

    target = null;
    CHECK(target.other() == nullptr);

    target = value;
    REQUIRE(target.other() != nullptr);
    CHECK(target.other() != value.other());
    CHECK(*target.other() == true);
}

TEST_CASE("external_variant_comparison" * doctest::test_suite("external")) {
    CHECK(make_union(true) == make_union(true));
    CHECK(make_union(false) != make_union(true));
    CHECK(make_union(false) < make_union(true));

    CHECK(make_union(std::nullopt) == make_union(std::nullopt));
    CHECK_FALSE(make_union(std::nullopt) < make_union(std::nullopt));

    CHECK(make_union(std::nullopt) != make_union(false));
    CHECK(make_union(std::nullopt) < make_union(false));
    CHECK_FALSE(make_union(false) < make_union(std::nullopt));
}

TEST_CASE("external_variant_serialize_null" * doctest::test_suite("external")) {
    std::ostringstream stream;
    CHECK_THROWS_WITH_AS(
        ic_cts::marshal_json(stream, make_union(std::nullopt)),
        "other cannot be null",
        std::runtime_error
    );
}

TEST_CASE("external_variant_deserialize_invalid" * doctest::test_suite("external")) {
    std::istringstream stream(R"({"_d": 10, "other": "bad"})");
    ExternalUnion value;
    CHECK_THROWS_AS(ic_cts::unmarshal_json(stream, value), std::runtime_error);
}
