//! 접속 인코딩. 모두 ASCII를 그대로 두는 인코딩만 쓴다(제어 문자와 앱의 표시가 깨지지 않게).

use encoding_rs::{self as rs, CoderResult, Decoder, Encoding, EUC_KR, UTF_8};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charset {
    Utf8,
    Cp949,
    Other(&'static Encoding),
}

impl Charset {
    pub const NAMES: [&'static str; 12] = [
        "utf-8", "cp949", "shift_jis", "euc-jp", "gbk", "gb18030", "big5", "windows-1252", "iso-8859-2", "iso-8859-15",
        "windows-1251", "koi8-r",
    ];

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "utf-8" => Charset::Utf8,
            "cp949" => Charset::Cp949,
            "shift_jis" => Charset::Other(rs::SHIFT_JIS),
            "euc-jp" => Charset::Other(rs::EUC_JP),
            "gbk" => Charset::Other(rs::GBK),
            "gb18030" => Charset::Other(rs::GB18030),
            "big5" => Charset::Other(rs::BIG5),
            "windows-1252" => Charset::Other(rs::WINDOWS_1252),
            "iso-8859-2" => Charset::Other(rs::ISO_8859_2),
            "iso-8859-15" => Charset::Other(rs::ISO_8859_15),
            "windows-1251" => Charset::Other(rs::WINDOWS_1251),
            "koi8-r" => Charset::Other(rs::KOI8_R),
            _ => return None,
        })
    }

    fn rs(self) -> &'static Encoding {
        match self {
            Charset::Utf8 => UTF_8,
            Charset::Cp949 => EUC_KR,
            Charset::Other(e) => e,
        }
    }

    /// 바꿀 수 없는 문자가 있으면 None.
    pub fn encode_strict(self, text: &str) -> Option<Vec<u8>> {
        if self == Charset::Utf8 {
            return Some(text.as_bytes().to_vec());
        }
        let (bytes, _, bad) = self.rs().encode(text);
        (!bad).then(|| bytes.into_owned())
    }

    /// 바꿀 수 없는 문자는 '?'로 보낸다.
    pub fn encode_lossy(self, text: &str) -> Vec<u8> {
        if let Some(b) = self.encode_strict(text) {
            return b;
        }
        let mut out = Vec::new();
        let mut buf = [0u8; 4];
        for c in text.chars() {
            match self.encode_strict(c.encode_utf8(&mut buf)) {
                Some(b) => out.extend(b),
                None => out.push(b'?'),
            }
        }
        out
    }

    /// 묶음 경계에서 글자가 나뉘어도 깨지지 않는 증분 디코더.
    pub fn decoder(self) -> IncrementalDecoder {
        IncrementalDecoder { inner: Some(self.rs().new_decoder_without_bom_handling()) }
    }
}

pub struct IncrementalDecoder {
    inner: Option<Decoder>,
}

impl IncrementalDecoder {
    pub fn decode(&mut self, mut data: &[u8], last: bool) -> String {
        let Some(dec) = self.inner.as_mut() else { return String::new() };
        let mut out = String::with_capacity(dec.max_utf8_buffer_length(data.len()).unwrap_or(data.len() * 3 + 16));
        loop {
            let (res, read, _) = dec.decode_to_string(data, &mut out, last);
            data = &data[read..];
            match res {
                CoderResult::InputEmpty => break,
                CoderResult::OutputFull => out.reserve(data.len() * 3 + 16),
            }
        }
        if last {
            self.inner = None; // 끝낸 디코더는 다시 쓰지 않는다
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_hangul_survives() {
        for cs in [Charset::Utf8, Charset::Cp949] {
            let bytes = cs.encode_strict("가나다 abc 힣").unwrap();
            for cut in 0..bytes.len() {
                let mut d = cs.decoder();
                let mut s = d.decode(&bytes[..cut], false);
                s += &d.decode(&bytes[cut..], false);
                s += &d.decode(b"", true);
                assert_eq!(s, "가나다 abc 힣");
            }
        }
        assert_eq!(Charset::Cp949.encode_strict("가").unwrap(), b"\xb0\xa1");
        assert!(Charset::Cp949.encode_strict("a😀").is_none());
        assert_eq!(Charset::Cp949.encode_lossy("a😀가"), b"a?\xb0\xa1");
    }

    #[test]
    fn other_charsets_round_trip_when_split() {
        for (name, text) in [
            ("shift_jis", "日本語 abc"), ("euc-jp", "日本語"), ("gbk", "中文 ls"), ("gb18030", "中文"), ("big5", "繁體"),
            ("windows-1252", "café"), ("iso-8859-2", "łódź"), ("iso-8859-15", "10 €"), ("windows-1251", "привет"), ("koi8-r", "привет"),
        ] {
            let cs = Charset::parse(name).unwrap();
            let bytes = cs.encode_strict(text).unwrap();
            for cut in 0..bytes.len() {
                let mut d = cs.decoder();
                assert_eq!(d.decode(&bytes[..cut], false) + &d.decode(&bytes[cut..], false), text, "{name}");
            }
        }
        assert!(Charset::parse("utf-16").is_none());
        for name in Charset::NAMES {
            let cs = Charset::parse(name).unwrap();
            assert_eq!(cs.encode_lossy("ls -l | \\ ~\r"), b"ls -l | \\ ~\r", "명령은 그대로 간다: {name}");
        }
    }

    #[test]
    fn dangling_byte_is_replaced_at_end() {
        let mut d = Charset::Utf8.decoder();
        assert_eq!(d.decode(b"\xea\xb0", false), "");
        assert_eq!(d.decode(b"", true), "\u{fffd}");
    }
}
