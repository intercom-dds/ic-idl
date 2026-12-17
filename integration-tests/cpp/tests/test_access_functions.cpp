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
#include <functional>
#include <memory>
#include <sstream>
#include <string>
#include <type_traits>
#include <utility>

#include "access_functions/annotations.h"
#include "access_functions/exceptions.h"
#include "access_functions/structs.h"
#include "access_functions/valuetypes.h"

TEST_CASE("access_functions_struct" * doctest::test_suite("access_functions")) {
    struct_types::WithDefaults value;
    const std::string name = "copied";
    value.count(3).name(name).value(1.5);

    const auto& view = value;
    static_assert(std::is_same_v<decltype(view.count()), int32_t>);
    static_assert(std::is_same_v<decltype(view.name()), const std::string&>);
    CHECK(view.count() == 3);
    CHECK(view.name() == "copied");
    CHECK(view.value() == 1.5);

    value.name(std::string("moved"));
    value.count() += 1;
    CHECK(view.name() == "moved");
    CHECK(view.count() == 4);
}

TEST_CASE("access_functions_inheritance" * doctest::test_suite("access_functions")) {
    const struct_types::Point3D value(1, 2, 3);
    struct_types::Point3D other(value);
    CHECK(other == value);
    CHECK(std::hash<struct_types::Point3D>()(other) == std::hash<struct_types::Point3D>()(value));

    other.x(5);
    CHECK(other.x() == 5);
    CHECK(value < other);
}

TEST_CASE("access_functions_optional" * doctest::test_suite("access_functions")) {
    annotation_types::OptionalStruct value;
    CHECK_FALSE(value.optional_int().has_value());

    value.optional_int(7);
    CHECK(value.optional_int() == 7);
}

TEST_CASE("access_functions_external" * doctest::test_suite("access_functions")) {
    annotation_types::SharedRefs value;
    const auto source = std::make_unique<std::string>("text");
    value.shared_string(source);
    REQUIRE(value.shared_string() != nullptr);
    CHECK(value.shared_string() != source);
    CHECK(*value.shared_string() == "text");

    auto moved = std::make_unique<std::string>("moved");
    const auto* address = moved.get();
    value.shared_string(std::move(moved));
    CHECK(value.shared_string().get() == address);

    const std::unique_ptr<std::string> null;
    value.shared_string(null);
    CHECK(value.shared_string() == nullptr);
}

TEST_CASE("access_functions_exception" * doctest::test_suite("access_functions")) {
    exception_types::SimpleError error(1, "message");
    error.error_code(2);
    CHECK(error.error_code() == 2);
    CHECK(error.message() == "message");
}

TEST_CASE("access_functions_valuetype" * doctest::test_suite("access_functions")) {
    valuetype_types::DerivedValue value(1, "name", "description");
    value.id(2);
    value.description("updated");
    CHECK(value.id() == 2);
    CHECK(value.name() == "name");
    CHECK(value.description() == "updated");
}

TEST_CASE("access_functions_json" * doctest::test_suite("access_functions")) {
    const struct_types::Point3D value(1, 2, 3);
    std::stringstream stream;
    ic_cts::marshal_json(stream, value);
    CHECK(stream.str().find("\"x\"") != std::string::npos);
    CHECK(stream.str().find("m_x_") == std::string::npos);

    struct_types::Point3D result;
    ic_cts::unmarshal_json(stream, result);
    CHECK(result == value);
}
