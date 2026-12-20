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

use intercom_cts::{Marshal, cdr2};

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(mutable)]
struct Empty {}

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(mutable)]
struct Skipped {
    #[cts(non_serialized)]
    cached: u32,
}

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(final)]
struct FinalHolder {
    empty: Empty,
    tail: u32,
}

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(mutable)]
struct MutableHolder {
    empty: Empty,
    tail: u32,
}

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(final)]
struct SkippedHolder {
    skipped: Skipped,
    tail: u32,
}

#[derive(Debug, Default, PartialEq, Marshal)]
#[cts(mutable)]
enum Event {
    #[default]
    Idle,
    Braces {},
}

#[test]
fn empty_in_final_struct() {
    let holder = FinalHolder {
        empty: Empty {},
        tail: 9,
    };

    let bytes = cdr2::to_le_bytes(&holder).unwrap();
    let decoded: FinalHolder = cdr2::from_le_bytes(&bytes).unwrap();
    assert_eq!(decoded, holder);
}

#[test]
fn empty_in_mutable_struct() {
    let holder = MutableHolder {
        empty: Empty {},
        tail: 9,
    };

    let bytes = cdr2::to_le_bytes(&holder).unwrap();
    let decoded: MutableHolder = cdr2::from_le_bytes(&bytes).unwrap();
    assert_eq!(decoded, holder);
}

#[test]
fn non_serialized_fields_only() {
    let holder = SkippedHolder {
        skipped: Skipped { cached: 0 },
        tail: 9,
    };

    let bytes = cdr2::to_le_bytes(&holder).unwrap();
    let decoded: SkippedHolder = cdr2::from_le_bytes(&bytes).unwrap();
    assert_eq!(decoded, holder);
}

#[test]
fn empty_variant_sequence() {
    let events = vec![Event::Braces {}, Event::Idle];

    let bytes = cdr2::to_le_bytes(&events).unwrap();
    let decoded: Vec<Event> = cdr2::from_le_bytes(&bytes).unwrap();
    assert_eq!(decoded, events);
}
