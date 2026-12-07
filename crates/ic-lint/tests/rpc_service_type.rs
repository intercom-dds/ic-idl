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

use common::{lint_hir, test_lint_hir};
use insta::assert_snapshot;

#[test]
fn service_alias_and_inheritance() {
    let source = r"
@DDSService
interface Base {};

typedef Base Alias;

@DDSService
interface Derived : Alias {};
";

    let report = lint_hir(source);
    assert!(report.errors.is_empty());
    assert!(report.warnings.is_empty());
}

#[test]
fn plain_interface_member() {
    let source = r"
interface Plain {};

struct Holder {
    Plain reference;
};
";

    let report = lint_hir(source);
    assert!(report.errors.is_empty());
    assert!(report.warnings.is_empty());
}

#[test]
fn service_as_struct_member() {
    let source = r"
@DDSService
interface Svc {};

struct Holder {
    Svc service;
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn service_as_parameter() {
    let source = r"
@DDSService
interface First {};

@DDSService
interface Second {
    void use(in First first);
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn service_as_return_type() {
    let source = r"
@DDSService
interface First {};

@DDSService
interface Second {
    First get();
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn service_as_attribute_type() {
    let source = r"
@DDSService
interface First {};

@DDSService
interface Second {
    attribute First first;
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn service_as_union_variant() {
    let source = r"
@DDSService
interface Svc {};

union Choice switch (long) {
    case 1: Svc service;
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn service_in_sequence() {
    let source = r"
@DDSService
interface Svc {};

struct Holder {
    sequence<Svc> services;
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn service_in_sequence_alias() {
    let source = r"
@DDSService
interface Svc {};

typedef sequence<Svc> Services;
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn service_alias_as_member() {
    let source = r"
@DDSService
interface Svc {};

typedef Svc Alias;

struct Holder {
    Alias service;
};
";

    assert_snapshot!(test_lint_hir(source));
}

#[test]
fn forward_declared_service_as_member() {
    let source = r"
interface Svc;

struct Holder {
    Svc service;
};

@DDSService
interface Svc {};
";

    assert_snapshot!(test_lint_hir(source));
}
