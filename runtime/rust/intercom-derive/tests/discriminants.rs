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

use intercom_cts::{Marshal, cdr2, json};

const BASE: i32 = 100;

#[derive(Debug, Default, Clone, Copy, PartialEq, Marshal)]
enum Level {
    #[default]
    Off,
    #[cts(disc = 5)]
    Low,
    Mid,
    #[cts(disc = BASE)]
    High,
    Max,
}

#[derive(Debug, Default, PartialEq, Marshal)]
enum Message {
    #[default]
    Idle,
    #[cts(disc = 10)]
    Ping {
        seq: u32,
    },
    End,
    #[cts(disc = BASE * 2)]
    Data(u8),
    More {
        text: String,
    },
    Last,
}

fn messages() -> [Message; 6] {
    [
        Message::Idle,
        Message::Ping { seq: 7 },
        Message::End,
        Message::Data(8),
        Message::More {
            text: "more".to_string(),
        },
        Message::Last,
    ]
}

#[test]
fn enum_discs() {
    let levels = [Level::Off, Level::Low, Level::Mid, Level::High, Level::Max];
    let discs = [0i32, 5, 6, 100, 101];

    for (level, disc) in levels.into_iter().zip(discs) {
        let bytes = cdr2::to_le_bytes(&level).unwrap();
        let decoded: Level = cdr2::from_le_bytes(&bytes).unwrap();
        assert_eq!(bytes, disc.to_le_bytes());
        assert_eq!(decoded, level);

        let text = json::to_string(&level, false).unwrap();
        let decoded: Level = json::from_str(&text).unwrap();
        assert_eq!(decoded, level);
    }
}

#[test]
fn union_discs() {
    let discs: Vec<_> = messages().iter().map(Message::disc).collect();
    assert_eq!(discs, [0, 10, 11, 200, 201, 202]);
}

#[test]
fn union_roundtrip() {
    for message in messages() {
        let bytes = cdr2::to_le_bytes(&message).unwrap();
        let decoded: Message = cdr2::from_le_bytes(&bytes).unwrap();
        assert_eq!(decoded, message);

        let text = json::to_string(&message, false).unwrap();
        let decoded: Message = json::from_str(&text).unwrap();
        assert_eq!(decoded, message);
    }
}
