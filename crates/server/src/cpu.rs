//! What this computer's processor can do, for the local speech models.
//!
//! Parakeet's int8 files run through ONNX Runtime's 8-bit integer maths (unsigned
//! activations times signed weights, "U8S8"). On x86 processors without VNNI
//! (AVX512-VNNI or AVX-VNNI), ONNX Runtime does that maths with an instruction
//! (VPMADDUBSW) whose sums can saturate, which its own quantization guide warns
//! about. On such processors Parakeet hears wrong words or none: in CI, an AMD
//! EPYC 7763 (AVX2, no VNNI) heard "Fly to Tokyo." as "Flicht tofje af" or as
//! nothing, while every runner with VNNI heard it right. Moonshine (float) and
//! Whisper (whisper.cpp) don't use that maths and are fine there. Arm processors
//! take ONNX Runtime's own dot-product path and are left as they were.

use std::sync::OnceLock;

/// A test switch (environment variable only, not .env): `NL_TEST_NO_VNNI=1` makes
/// the app act as on an x86 processor without VNNI, so CI can check that path on
/// any runner.
const TEST_NO_VNNI: &str = "NL_TEST_NO_VNNI";

pub struct Cpu {
    /// The processor's name as it reports it (or the architecture when it gives none).
    pub name: String,
    pub x86: bool,
    /// AVX512-VNNI or AVX-VNNI, as the processor and the operating system report it.
    pub vnni: bool,
}

pub fn get() -> &'static Cpu {
    static CPU: OnceLock<Cpu> = OnceLock::new();
    CPU.get_or_init(|| {
        let mut c = detect();
        if std::env::var(TEST_NO_VNNI).is_ok_and(|v| v.trim() == "1") {
            c.x86 = true;
            c.vnni = false;
            c.name = format!("{} [{TEST_NO_VNNI}=1]", c.name);
        }
        c
    })
}

/// Whether Parakeet's int8 files hear right on this processor: any non-x86
/// processor, or an x86 one with VNNI.
pub fn int8_speech_ok() -> bool {
    let c = get();
    !c.x86 || c.vnni
}

/// One line for the log, the voice settings and Feed Health.
pub fn describe() -> String {
    let c = get();
    if !c.x86 {
        return format!("{} ({})", c.name, std::env::consts::ARCH);
    }
    format!("{} ({})", c.name, if c.vnni { "has VNNI" } else { "no VNNI" })
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
fn detect() -> Cpu {
    let vnni = std::arch::is_x86_feature_detected!("avx512vnni") || std::arch::is_x86_feature_detected!("avxvnni");
    let name = brand().unwrap_or_else(|| "x86 processor".to_string());
    Cpu { name, x86: true, vnni }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
fn detect() -> Cpu {
    Cpu { name: format!("{} processor", std::env::consts::ARCH), x86: false, vnni: false }
}

/// The brand string from CPUID leaves 0x80000002 to 0x80000004.
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(unused_unsafe)]
fn brand() -> Option<String> {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::__cpuid;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::__cpuid;
    // CPUID is on every x86-64 processor and on every x86 one Rust's std still runs on.
    let max = unsafe { __cpuid(0x8000_0000) }.eax;
    if max < 0x8000_0004 {
        return None;
    }
    let mut bytes = Vec::with_capacity(48);
    for leaf in 0x8000_0002u32..=0x8000_0004 {
        let r = unsafe { __cpuid(leaf) };
        for v in [r.eax, r.ebx, r.ecx, r.edx] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    clean(&bytes)
}

/// Brand bytes to one tidy line of plain text: stops at the first NUL, keeps
/// printable ASCII and folds runs of spaces.
#[cfg_attr(not(any(target_arch = "x86_64", target_arch = "x86")), allow(dead_code))]
fn clean(bytes: &[u8]) -> Option<String> {
    let s: String = bytes.iter().take_while(|b| **b != 0).filter(|b| b.is_ascii_graphic() || **b == b' ').map(|b| *b as char).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_bytes_become_one_line() {
        let mut b = b"  AMD EPYC 7763 64-Core Processor   ".to_vec();
        b.extend_from_slice(&[0, 0, b'x']);
        assert_eq!(clean(&b).as_deref(), Some("AMD EPYC 7763 64-Core Processor"));
        assert_eq!(clean(&[0, 0]), None);
        assert_eq!(clean(b"\x01\x02"), None);
    }

    #[test]
    fn this_processor_is_described() {
        let d = describe();
        assert!(!d.is_empty(), "{d}");
        println!("this processor: {d}; Parakeet int8 ok: {}", int8_speech_ok());
    }
}
